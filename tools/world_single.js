const ready = [];
const turn = new MessageChannel();
turn.port1.onmessage = () => {
  for (const resume of ready.splice(0)) resume();
};
function resumeSoon(resume) {
  ready.push(resume);
  if (ready.length === 1) turn.port2.postMessage(0);
}
const yieldTurn = () => new Promise((resolve) => resumeSoon(() => resolve(0)));
const later = (ms, then) => setTimeout(then, Math.min(Math.ceil(ms), 0x7fffffff));

const waiters = new Map();

function dropWaiter(w) {
  const set = waiters.get(w.addr);
  if (!set) return;
  set.delete(w);
  if (set.size === 0) waiters.delete(w.addr);
}

function futexWait(addr, expected, timeout) {
  if (new Int32Array(memory.buffer)[addr >>> 2] !== expected) return 1;
  return new Promise((resolve) => {
    const w = { addr, resolve, timer: 0 };
    let set = waiters.get(addr);
    if (!set) waiters.set(addr, (set = new Set()));
    set.add(w);
    if (timeout >= 0n) {
      w.timer = later(Number(timeout) / 1e6, () => {
        dropWaiter(w);
        resolve(2);
      });
    }
  });
}

function futexWake(addr, count) {
  let woken = 0;
  for (const w of waiters.get(addr) ?? []) {
    if (woken >= count) break;
    woken++;
    clearTimeout(w.timer);
    dropWaiter(w);
    resumeSoon(() => w.resolve(0));
  }
  return woken;
}

Atomics.wait = () => "timed-out";
function sleepThenPoll(inPtr, outPtr, count, neventsPtr) {
  const v = view();
  let wait = Infinity;
  for (let i = 0; i < count >>> 0; i++) {
    const sub = (inPtr >>> 0) + i * SUBSCRIPTION_SIZE;
    if (v.getUint8(sub + 8) !== EVENTTYPE_CLOCK) wait = 0;
    else {
      let due = v.getBigUint64(sub + 24, true);
      if (v.getUint16(sub + 40, true) & SUBCLOCK_ABSTIME) due -= clockNow(v.getUint32(sub + 16, true));
      wait = Math.min(wait, Math.max(0, Number(due) / 1e6));
    }
  }
  const finish = () => pollOneoff(inPtr, outPtr, count, neventsPtr);
  if (wait === Infinity) return finish();
  return (wait > 0 ? new Promise((resolve) => later(wait, resolve)) : yieldTurn()).then(finish);
}

let fsBusy = 0;
let fsTail = Promise.resolve();

function call(op, a0, a1, a2, a3, a4, a5, a6, wide) {
  const client = {
    i32: Int32Array.of(0, op, 0, a0, a1, a2, a3, a4, a5, a6),
    b64: [typeof wide === "bigint" ? wide : 0n],
  };
  const run = () => {
    try {
      const result = dispatch(client);
      return result instanceof Promise ? result.catch(errnoOf) : result;
    } catch (e) {
      return errnoOf(e);
    }
  };
  let result = fsBusy === 0 ? run() : fsTail.then(run);
  if (!(result instanceof Promise)) return result;
  fsBusy++;
  fsTail = result = result.finally(() => fsBusy--);
  return result;
}

const named = (name) => Object.assign(new Error(name), { name });
const dirty = new Set();
let saveTimer = 0;

function pathOf(node) {
  const names = [];
  for (; node.parent; node = node.parent) names.unshift(node.name);
  return names.join("/");
}

function touch(node) {
  if (node.kind === "directory") {
    for (const child of node.children.values()) touch(child);
    return;
  }
  const path = pathOf(node);
  if (!path.startsWith("saves/")) return;
  dirty.add(path);
  if (!saveTimer) saveTimer = setTimeout(sendDirty, 1000);
}

function sendDirty() {
  clearTimeout(saveTimer);
  saveTimer = 0;
  if (dirty.size === 0) return;
  const files = [];
  const moved = [];
  for (const path of dirty) {
    let node = saved;
    for (const part of path.split("/")) node = node && node.kind === "directory" ? node.children.get(part) : null;
    const data = node && node.kind === "file" ? node.bytes.slice(0, node.size).buffer : null;
    if (data) moved.push(data);
    files.push([path, data]);
  }
  dirty.clear();
  self.postMessage({ t: "persist", files }, moved);
}

class SavedNode {
  constructor(kind, name, parent) {
    this.kind = kind;
    this.name = name;
    this.parent = parent;
  }
  move(parent, name) {
    touch(this);
    this.parent.children.delete(this.name);
    this.parent = parent;
    this.name = name;
    parent.children.set(name, this);
    touch(this);
  }
}

class SavedFile extends SavedNode {
  bytes = new Uint8Array(0);
  size = 0;
  mtime = Date.now();
  resize(size) {
    if (size > this.bytes.length) {
      const grown = new Uint8Array(Math.max(size, this.bytes.length * 2));
      grown.set(this.bytes.subarray(0, this.size));
      this.bytes = grown;
    } else if (size < this.size) this.bytes.fill(0, size, this.size);
    this.size = size;
  }
  getFile() {
    return {
      size: this.size,
      lastModified: this.mtime,
      arrayBuffer: () => this.bytes.slice(0, this.size).buffer,
    };
  }
  changed() {
    this.mtime = Date.now();
    touch(this);
  }
  createSyncAccessHandle() {
    return {
      read: (to, { at }) => {
        const part = this.bytes.subarray(Math.min(at, this.size), Math.min(at + to.length, this.size));
        to.set(part);
        return part.length;
      },
      write: (from, { at }) => {
        if (at + from.length > this.size) this.resize(at + from.length);
        this.bytes.set(from, at);
        this.changed();
        return from.length;
      },
      truncate: (size) => {
        this.resize(size);
        this.changed();
      },
      getSize: () => this.size,
      flush() {},
      close() {},
    };
  }
}

class SavedDir extends SavedNode {
  children = new Map();
  child(Kind, kind, name, create) {
    let node = this.children.get(name);
    if (!node && create) {
      node = new Kind(kind, name, this);
      this.children.set(name, node);
      touch(node);
    }
    if (!node) throw named("NotFoundError");
    if (node.kind !== kind) throw named("TypeMismatchError");
    return node;
  }
  async getDirectoryHandle(name, options) {
    return this.child(SavedDir, "directory", name, options?.create);
  }
  async getFileHandle(name, options) {
    return this.child(SavedFile, "file", name, options?.create);
  }
  async removeEntry(name, options) {
    const node = this.children.get(name);
    if (!node) throw named("NotFoundError");
    if (node.kind === "directory" && node.children.size > 0 && !options?.recursive) {
      throw named("InvalidModificationError");
    }
    touch(node);
    this.children.delete(name);
  }
  async *keys() {
    yield* [...this.children.keys()];
  }
  async *entries() {
    yield* [...this.children];
  }
}

const saved = new SavedDir("directory", "", null);

function restore(files) {
  for (const [path, data] of files) {
    const parts = path.split("/");
    const name = parts.pop();
    let dir = saved;
    for (const part of parts) dir = dir.child(SavedDir, "directory", part, true);
    const file = dir.child(SavedFile, "file", name, true);
    file.bytes = new Uint8Array(data);
    file.size = data.byteLength;
  }
  clearTimeout(saveTimer);
  saveTimer = 0;
  dirty.clear();
}

let imports = null;

function greenImports() {
  const out = importsFor(compiled);
  const wasi = out.wasi_snapshot_preview1;
  const seek = wasi.fd_seek;
  wasi.fd_seek = (fd, offset, whence, out) => {
    if (out === 1) return futexWait(fd >>> 0, whence, offset);
    if (out === 3) return futexWake(fd >>> 0, Number(offset));
    return seek(fd, offset, whence, out);
  };
  wasi.sched_yield = yieldTurn;
  wasi.poll_oneoff = sleepThenPoll;
  for (const name of Object.keys(wasi)) {
    if (/^(fd_|path_|sched_yield$|poll_oneoff$)/.test(name)) wasi[name] = new WebAssembly.Suspending(wasi[name]);
  }
  return out;
}

function startThread(tid, arg) {
  resumeSoon(async () => {
    try {
      const { exports } = new WebAssembly.Instance(compiled, imports);
      await WebAssembly.promising(exports.wasi_thread_start)(tid, arg);
    } catch (e) {
      consoleFlush();
      fatal(`thread ${tid}: ${describe(e)}`);
    }
  });
}

let mainTail = Promise.resolve();
function onMain(job) {
  const result = mainTail.then(job);
  mainTail = result.catch(fatal);
  return result;
}

async function greenError() {
  const len = (await x.tw_error(world, 0, 0)) >>> 0;
  if (len === 0) return "";
  const ptr = (await x.tw_alloc(len)) >>> 0;
  await x.tw_error(world, ptr, len);
  const text = readString(ptr, len);
  await x.tw_dealloc(ptr, len);
  return text;
}

async function greenPoll() {
  if (finished || (await x.tw_poll(world, statusPtr)) !== 0) return;
  const v = view();
  const state = v.getUint32(statusPtr, true);
  const done = v.getUint32(statusPtr + 4, true);
  const total = v.getUint32(statusPtr + 8, true);
  const error = state === STATE_FAILED ? await greenError() : "";
  const now = JSON.stringify([state, done, total, error]);
  if (now === lastStatus) return;
  lastStatus = now;
  const ended = state === STATE_STOPPED || state === STATE_FAILED;
  if (ended) sendDirty();
  toPage({ t: "status", state, done, total, error });
  if (ended) {
    finished = true;
    clearInterval(pollTimer);
  }
}

async function greenWrite(data) {
  const len = data.byteLength;
  if (len === 0) return;
  if (len > writeCap) {
    if (writePtr) await x.tw_dealloc(writePtr, writeCap);
    writeCap = Math.max(len, writeCap * 2, WRITE_MIN);
    writePtr = (await x.tw_alloc(writeCap)) >>> 0;
    if (writePtr === 0) throw new Error("the world could not allocate a write buffer");
  }
  bytes().set(new Uint8Array(data), writePtr);
  await x.tw_write(world, writePtr, len);
}

function greenMessage(m) {
  if (finished || !m) return;
  onMain(async () => {
    if (m.t === "write") await greenWrite(m.data);
    else if (m.t === "pause") await x.tw_set_paused(world, m.on ? 1 : 0);
    else if (m.t === "save") await x.tw_save(world);
    else if (m.t === "stop") await x.tw_stop(world);
  }).catch(() => {});
}

async function greenStart(start) {
  role = "control";
  label = "main";
  const binary = new Uint8Array(await start.module.arrayBuffer());
  const { initial, maximum } = memoryImport(binary);
  compiled = await WebAssembly.compile(binary);
  memory = new WebAssembly.Memory({ initial, maximum });
  counter = new Int32Array(1);

  memRoot = buildTree(start.data);
  restore(start.files);
  opfsRoot = saved;
  for (const fd of [0, 1, 2]) fds.set(fd, { kind: "stdio", pos: 0, append: false });
  fds.set(3, { kind: "dir", comps: [], pos: 0, append: false, list: null });

  imports = greenImports();
  const { exports } = await WebAssembly.instantiate(compiled, imports);
  x = {};
  for (const name of Object.keys(exports)) {
    if (name === "_initialize" || name.startsWith("tw_")) x[name] = WebAssembly.promising(exports[name]);
  }
  await x._initialize();
  const abi = (await x.tw_abi_version()) >>> 0;
  if (abi !== ABI_VERSION) throw new Error(`the world module speaks version ${abi}, this page expects ${ABI_VERSION}`);
  statusPtr = (((await x.tw_alloc(16)) >>> 0) + 3) & ~3;

  const config = encoder.encode(JSON.stringify({ ...JSON.parse(start.config), threads: 2 }));
  const configPtr = (await x.tw_alloc(config.length)) >>> 0;
  bytes().set(config, configPtr);
  world = (await x.tw_start(configPtr, config.length)) >>> 0;
  await x.tw_dealloc(configPtr, config.length);
  if (world === 0) throw new Error("the world refused its configuration");
}

self.onmessage = (first) => {
  self.onmessage = (e) => greenMessage(e.data);
  onMain(() => greenStart(first.data)).then(
    () => {
      let polling = false;
      pollTimer = setInterval(() => {
        if (polling) return;
        polling = true;
        onMain(greenPoll).then(
          () => (polling = false),
          () => {},
        );
      }, POLL_MS);
    },
    () => {},
  );
};
