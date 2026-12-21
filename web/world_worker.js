"use strict";

const ABI_VERSION = 5;

const POLL_MS = 40;

const STATE_STOPPED = 4;
const STATE_FAILED = 5;

const LOCATE_PENDING = 0;

const WRITE_MIN = 64 * 1024;

const OPFS_DIR = "torch-world";

const ENVIRONMENT = ["RUST_MIN_STACK=2097152", "RUST_BACKTRACE=0"];

const E = {
  SUCCESS: 0,
  AGAIN: 6,
  BADF: 8,
  BUSY: 10,
  EXIST: 20,
  INVAL: 28,
  IO: 29,
  ISDIR: 31,
  NAMETOOLONG: 37,
  NOENT: 44,
  NOSPC: 51,
  NOSYS: 52,
  NOTDIR: 54,
  NOTEMPTY: 55,
  ACCES: 2,
  ROFS: 69,
  SPIPE: 70,
  NOTCAPABLE: 76,
};

const FILETYPE_CHARACTER_DEVICE = 2;
const FILETYPE_DIRECTORY = 3;
const FILETYPE_REGULAR_FILE = 4;

const O_CREAT = 1;
const O_DIRECTORY = 2;
const O_EXCL = 4;
const O_TRUNC = 8;

const FDFLAG_APPEND = 1;

const ALL_RIGHTS = (1n << 29n) - 1n;

const CLOCK_REALTIME = 0;
const CLOCK_MONOTONIC = 1;
const CLOCK_PROCESS_CPUTIME = 2;
const CLOCK_THREAD_CPUTIME = 3;

const EVENTTYPE_CLOCK = 0;
const SUBCLOCK_ABSTIME = 1;
const SUBSCRIPTION_SIZE = 48;
const EVENT_SIZE = 32;

const TID_LIMIT = 0x20000000;

const RPC_BYTES = 72;
const RPC_INTS = 10;
const RPC_IDLE = 0;
const RPC_PENDING = 1;
const RPC_DONE = 2;

const OP_PRESTAT_GET = 1;
const OP_PRESTAT_DIR_NAME = 2;
const OP_FDSTAT_GET = 3;
const OP_FDSTAT_SET_FLAGS = 4;
const OP_FILESTAT_GET = 5;
const OP_FILESTAT_SET_SIZE = 6;
const OP_CLOSE = 7;
const OP_READ = 8;
const OP_PREAD = 9;
const OP_WRITE = 10;
const OP_PWRITE = 11;
const OP_SEEK = 12;
const OP_TELL = 13;
const OP_SYNC = 14;
const OP_READDIR = 15;
const OP_PATH_OPEN = 16;
const OP_PATH_FILESTAT_GET = 17;
const OP_PATH_CREATE_DIRECTORY = 18;
const OP_PATH_REMOVE_DIRECTORY = 19;
const OP_PATH_UNLINK_FILE = 20;
const OP_PATH_RENAME = 21;

let role = "";
let label = "";
let memory = null;
let rpc = null;
let counter = null;

const decoder = new TextDecoder();
const encoder = new TextEncoder();

class ProcExit extends Error {
  constructor(code) {
    super(`the module called proc_exit(${code})`);
    this.name = "ProcExit";
  }
}

const describe = (e) => {
  if (e instanceof Error) return `${e.name}: ${e.message}`;
  return String(e);
};

const say = (...parts) => console.log(`[torch-world ${label}]`, ...parts);
const complain = (...parts) => console.error(`[torch-world ${label}]`, ...parts);

const view = () => new DataView(memory.buffer);
const bytes = () => new Uint8Array(memory.buffer);

const readString = (ptr, len) => decoder.decode(bytes().slice(ptr, ptr + len));

const clientFor = (port, block) => ({
  i32: new Int32Array(block, 0, RPC_INTS),
  b64: new BigInt64Array(block, 64, 1),
  port,
});

function call(op, a0, a1, a2, a3, a4, a5, a6, wide) {
  const s = rpc.i32;
  s[1] = op;
  s[2] = 0;
  s[3] = a0 | 0;
  s[4] = a1 | 0;
  s[5] = a2 | 0;
  s[6] = a3 | 0;
  s[7] = a4 | 0;
  s[8] = a5 | 0;
  s[9] = a6 | 0;
  rpc.b64[0] = typeof wide === "bigint" ? wide : 0n;
  Atomics.store(s, 0, RPC_PENDING);
  rpc.port.postMessage(0);
  while (Atomics.load(s, 0) === RPC_PENDING) Atomics.wait(s, 0, RPC_PENDING);
  const result = s[2];
  Atomics.store(s, 0, RPC_IDLE);
  return result;
}

const consoleText = { 1: "", 2: "" };
const consoleDecoders = { 1: new TextDecoder(), 2: new TextDecoder() };

function consoleWrite(fd, chunk) {
  let text = consoleText[fd] + consoleDecoders[fd].decode(chunk, { stream: true });
  let newline = text.indexOf("\n");
  while (newline >= 0) {
    const line = text.slice(0, newline);
    if (fd === 1) say(line);
    else complain(line);
    text = text.slice(newline + 1);
    newline = text.indexOf("\n");
  }
  consoleText[fd] = text;
}

function consoleFlush() {
  for (const fd of [1, 2]) {
    const rest = consoleText[fd] + consoleDecoders[fd].decode();
    consoleText[fd] = "";
    if (rest === "") continue;
    if (fd === 1) say(rest);
    else complain(rest);
  }
}

const environBytes = ENVIRONMENT.map((entry) => encoder.encode(`${entry}\0`));

const randomScratch = new Uint8Array(65536);

const sleepCell = new Int32Array(new SharedArrayBuffer(4));

function clockNow(id) {
  switch (id) {
    case CLOCK_REALTIME:
      return BigInt(Date.now()) * 1000000n;
    case CLOCK_MONOTONIC:
    case CLOCK_PROCESS_CPUTIME:
    case CLOCK_THREAD_CPUTIME:
      return BigInt(Math.floor((performance.timeOrigin + performance.now()) * 1e6));
    default:
      return -1n;
  }
}

function pollOneoff(inPtr, outPtr, count, neventsPtr) {
  inPtr >>>= 0;
  outPtr >>>= 0;
  count >>>= 0;
  neventsPtr >>>= 0;
  if (count === 0) return E.INVAL;

  const due = new Array(count);
  const errors = new Array(count);
  let wait = Infinity;
  let v = view();
  for (let i = 0; i < count; i++) {
    const sub = inPtr + i * SUBSCRIPTION_SIZE;
    errors[i] = E.SUCCESS;
    if (v.getUint8(sub + 8) !== EVENTTYPE_CLOCK) {
      due[i] = 0;
    } else {
      const id = v.getUint32(sub + 16, true);
      const timeout = v.getBigUint64(sub + 24, true);
      const flags = v.getUint16(sub + 40, true);
      if (flags & SUBCLOCK_ABSTIME) {
        const now = clockNow(id);
        if (now < 0n) {
          errors[i] = E.INVAL;
          due[i] = 0;
        } else {
          due[i] = Math.max(0, Number(timeout - now) / 1e6);
        }
      } else {
        due[i] = Number(timeout) / 1e6;
      }
    }
    wait = Math.min(wait, due[i]);
  }

  if (wait > 0 && wait !== Infinity) Atomics.wait(sleepCell, 0, 0, wait);

  v = view();
  let fired = 0;
  for (let i = 0; i < count; i++) {
    if (due[i] > wait) continue;
    const sub = inPtr + i * SUBSCRIPTION_SIZE;
    const event = outPtr + fired * EVENT_SIZE;
    new Uint8Array(memory.buffer, event, EVENT_SIZE).fill(0);
    v.setBigUint64(event, v.getBigUint64(sub, true), true);
    v.setUint16(event + 8, errors[i], true);
    v.setUint8(event + 10, v.getUint8(sub + 8));
    fired++;
  }
  v.setUint32(neventsPtr, fired, true);
  return E.SUCCESS;
}

function fdWrite(fd, iovs, count, writtenPtr) {
  if (fd !== 1 && fd !== 2) return call(OP_WRITE, fd, iovs, count, writtenPtr);
  iovs >>>= 0;
  count >>>= 0;
  const v = view();
  const all = bytes();
  let total = 0;
  for (let i = 0; i < count; i++) {
    const ptr = v.getUint32(iovs + i * 8, true);
    const len = v.getUint32(iovs + i * 8 + 4, true);
    if (len === 0) continue;
    consoleWrite(fd, all.slice(ptr, ptr + len));
    total += len;
  }
  v.setUint32(writtenPtr >>> 0, total, true);
  return E.SUCCESS;
}

function fdRead(fd, iovs, count, readPtr) {
  if (fd === 0) {
    view().setUint32(readPtr >>> 0, 0, true);
    return E.SUCCESS;
  }
  return call(OP_READ, fd, iovs, count, readPtr);
}

function wasiImports() {
  return {
    args_get: () => E.SUCCESS,
    args_sizes_get: (argc, size) => {
      const v = view();
      v.setUint32(argc >>> 0, 0, true);
      v.setUint32(size >>> 0, 0, true);
      return E.SUCCESS;
    },
    environ_get: (environ, buf) => {
      environ >>>= 0;
      buf >>>= 0;
      const v = view();
      const all = bytes();
      let at = buf;
      environBytes.forEach((entry, i) => {
        v.setUint32(environ + i * 4, at, true);
        all.set(entry, at);
        at += entry.length;
      });
      return E.SUCCESS;
    },
    environ_sizes_get: (countPtr, sizePtr) => {
      const v = view();
      v.setUint32(countPtr >>> 0, environBytes.length, true);
      v.setUint32(
        sizePtr >>> 0,
        environBytes.reduce((sum, entry) => sum + entry.length, 0),
        true,
      );
      return E.SUCCESS;
    },
    clock_res_get: (id, out) => {
      if (clockNow(id) < 0n) return E.INVAL;
      view().setBigUint64(out >>> 0, 1000n, true);
      return E.SUCCESS;
    },
    clock_time_get: (id, _precision, out) => {
      const now = clockNow(id);
      if (now < 0n) return E.INVAL;
      view().setBigUint64(out >>> 0, now, true);
      return E.SUCCESS;
    },
    random_get: (ptr, len) => {
      ptr >>>= 0;
      len >>>= 0;
      while (len > 0) {
        const n = Math.min(len, randomScratch.length);
        const part = randomScratch.subarray(0, n);
        crypto.getRandomValues(part);
        bytes().set(part, ptr);
        ptr += n;
        len -= n;
      }
      return E.SUCCESS;
    },
    sched_yield: () => E.SUCCESS,
    proc_exit: (code) => {
      throw new ProcExit(code);
    },
    poll_oneoff: pollOneoff,

    fd_write: fdWrite,
    fd_read: fdRead,
    fd_pread: (fd, iovs, count, offset, out) =>
      call(OP_PREAD, fd, iovs, count, out, 0, 0, 0, offset),
    fd_pwrite: (fd, iovs, count, offset, out) =>
      call(OP_PWRITE, fd, iovs, count, out, 0, 0, 0, offset),
    fd_prestat_get: (fd, out) => call(OP_PRESTAT_GET, fd, out),
    fd_prestat_dir_name: (fd, ptr, len) => call(OP_PRESTAT_DIR_NAME, fd, ptr, len),
    fd_fdstat_get: (fd, out) => call(OP_FDSTAT_GET, fd, out),
    fd_fdstat_set_flags: (fd, flags) => call(OP_FDSTAT_SET_FLAGS, fd, flags),
    fd_filestat_get: (fd, out) => call(OP_FILESTAT_GET, fd, out),
    fd_filestat_set_size: (fd, size) =>
      call(OP_FILESTAT_SET_SIZE, fd, 0, 0, 0, 0, 0, 0, size),
    fd_close: (fd) => call(OP_CLOSE, fd),
    fd_seek: (fd, offset, whence, out) =>
      call(OP_SEEK, fd, whence, out, 0, 0, 0, 0, offset),
    fd_tell: (fd, out) => call(OP_TELL, fd, out),
    fd_sync: (fd) => call(OP_SYNC, fd),
    fd_datasync: (fd) => call(OP_SYNC, fd),
    fd_readdir: (fd, buf, len, cookie, used) =>
      call(OP_READDIR, fd, buf, len, used, 0, 0, 0, cookie),
    fd_advise: () => E.SUCCESS,
    fd_allocate: () => E.SUCCESS,
    fd_filestat_set_times: () => E.SUCCESS,
    path_filestat_set_times: () => E.SUCCESS,
    path_open: (dirfd, dirflags, path, len, oflags, _rightsBase, _inheriting, fdflags, out) =>
      call(OP_PATH_OPEN, dirfd, dirflags, path, len, oflags, fdflags, out),
    path_filestat_get: (fd, flags, path, len, out) =>
      call(OP_PATH_FILESTAT_GET, fd, flags, path, len, out),
    path_create_directory: (fd, path, len) => call(OP_PATH_CREATE_DIRECTORY, fd, path, len),
    path_remove_directory: (fd, path, len) => call(OP_PATH_REMOVE_DIRECTORY, fd, path, len),
    path_unlink_file: (fd, path, len) => call(OP_PATH_UNLINK_FILE, fd, path, len),
    path_rename: (fd, path, len, newFd, newPath, newLen) =>
      call(OP_PATH_RENAME, fd, path, len, newFd, newPath, newLen),
    path_readlink: () => E.INVAL,
  };
}

function threadSpawn(arg) {
  const tid = Atomics.add(counter, 0, 1) + 1;
  if (tid <= 0 || tid >= TID_LIMIT) return -E.AGAIN;
  if (role === "control") {
    try {
      startThread(tid, arg);
    } catch (e) {
      complain(`could not start thread ${tid}:`, e);
      return -E.AGAIN;
    }
  } else {
    self.postMessage({ t: "spawn", tid, arg });
  }
  return tid;
}

function emit(ptr, len) {
  len >>>= 0;
  const data = new ArrayBuffer(len);
  new Uint8Array(data).set(new Uint8Array(memory.buffer, ptr >>> 0, len));
  if (role === "control") toPage({ t: "data", data }, [data]);
  else self.postMessage({ t: "data", data }, [data]);
}

const reportedMissing = new Set();

const missingImport = (module, name) => () => {
  const key = `${module}.${name}`;
  if (!reportedMissing.has(key)) {
    reportedMissing.add(key);
    complain(`${key} is not implemented; it returns ENOSYS`);
  }
  return E.NOSYS;
};

function importsFor(module) {
  const provided = {
    wasi_snapshot_preview1: wasiImports(),
    wasi: { "thread-spawn": threadSpawn },
    torch_world_host: { emit },
  };
  const out = {};
  for (const imp of WebAssembly.Module.imports(module)) {
    const space = out[imp.module] || (out[imp.module] = {});
    if (imp.kind === "memory") {
      space[imp.name] = memory;
    } else if (imp.kind === "function") {
      const group = provided[imp.module];
      const fn =
        group && Object.prototype.hasOwnProperty.call(group, imp.name) ? group[imp.name] : null;
      space[imp.name] = typeof fn === "function" ? fn : missingImport(imp.module, imp.name);
    }
  }
  return out;
}

function memoryImport(buf) {
  let at = 0;
  const byte = () => {
    if (at >= buf.length) throw new Error("the module ends inside its import section");
    return buf[at++];
  };
  const uleb = () => {
    let result = 0;
    let scale = 1;
    for (;;) {
      const b = byte();
      result += (b & 0x7f) * scale;
      if ((b & 0x80) === 0) return result;
      scale *= 128;
    }
  };
  const name = () => {
    const len = uleb();
    const text = decoder.decode(buf.subarray(at, at + len));
    at += len;
    return text;
  };
  const limits = () => {
    const flags = byte();
    if (flags > 7) throw new Error(`memory limits with flags ${flags} are not supported`);
    const initial = uleb();
    const maximum = flags & 1 ? uleb() : undefined;
    return { initial, maximum, shared: (flags & 2) !== 0, memory64: (flags & 4) !== 0 };
  };

  if (buf.length < 8 || buf[0] !== 0 || buf[1] !== 0x61 || buf[2] !== 0x73 || buf[3] !== 0x6d) {
    throw new Error("the world module is not a WebAssembly binary");
  }
  at = 8;
  while (at < buf.length) {
    const id = byte();
    const size = uleb();
    const end = at + size;
    if (id !== 2) {
      at = end;
      continue;
    }
    const count = uleb();
    for (let i = 0; i < count; i++) {
      const module = name();
      const field = name();
      const kind = byte();
      switch (kind) {
        case 0:
          uleb();
          break;
        case 1:
          byte();
          limits();
          break;
        case 2:
          return { module, field, ...limits() };
        case 3:
          byte();
          byte();
          break;
        case 4:
          byte();
          uleb();
          break;
        default:
          throw new Error(`an import of unknown kind ${kind}`);
      }
    }
    break;
  }
  throw new Error("the world module imports no memory");
}

let x = null;
let world = 0;
let finished = false;
let pollTimer = 0;
let statusPtr = 0;
let lastStatus = null;
let writePtr = 0;
let writeCap = 0;
let compiled = null;
let fsWorker = null;
const threads = new Map();

function toPage(msg, transfer) {
  if (finished) return;
  self.postMessage(msg, transfer || []);
}

function fatal(why) {
  if (finished) return;
  const error = typeof why === "string" ? why : describe(why);
  complain(why);
  self.postMessage({ t: "fatal", error });
  finished = true;
  if (pollTimer) clearInterval(pollTimer);
  pollTimer = 0;
}

async function loadModule(cacheName, url) {
  const cache = await caches.open(cacheName);
  const response = await cache.match(url);
  if (!response) throw new Error("the world module is not installed in Cache Storage");
  return new Uint8Array(await response.arrayBuffer());
}

function startFs(data) {
  return new Promise((resolve, reject) => {
    let ready = false;
    fsWorker = new Worker(self.location.href, { name: "torch-world fs" });
    fsWorker.onmessage = (e) => {
      const m = e.data;
      if (!m) return;
      if (m.t === "ready") {
        ready = true;
        resolve();
      } else if (m.t === "error") {
        if (ready) fatal(`file system: ${m.error}`);
        else reject(new Error(`file system: ${m.error}`));
      }
    };
    fsWorker.onerror = (e) => {
      e.preventDefault();
      const why = `file system worker: ${e.message || "it failed to load"}`;
      if (ready) fatal(why);
      else reject(new Error(why));
    };
    const packed = data instanceof ArrayBuffer ? data : new ArrayBuffer(0);
    fsWorker.postMessage({ t: "fs", memory, data: packed }, [packed]);
  });
}

function connectFs() {
  const channel = new MessageChannel();
  const block = new SharedArrayBuffer(RPC_BYTES);
  fsWorker.postMessage({ t: "client", port: channel.port1, block }, [channel.port1]);
  return { port: channel.port2, block };
}

function startThread(tid, arg) {
  const worker = new Worker(self.location.href, { name: `torch-world thread ${tid}` });
  const link = connectFs();
  worker.onmessage = (e) => threadMessage(tid, e.data);
  worker.onerror = (e) => {
    e.preventDefault();
    fatal(`thread ${tid}: ${e.message || "the worker failed to start"}`);
  };
  worker.postMessage(
    {
      t: "thread",
      module: compiled,
      memory,
      tid,
      arg,
      counter: counter.buffer,
      port: link.port,
      block: link.block,
    },
    [link.port],
  );
  threads.set(tid, worker);
}

function threadMessage(tid, m) {
  if (!m) return;
  switch (m.t) {
    case "data":
      toPage({ t: "data", data: m.data }, [m.data]);
      break;
    case "spawn":
      try {
        startThread(m.tid, m.arg);
      } catch (e) {
        fatal(`could not start thread ${m.tid}: ${describe(e)}`);
      }
      break;
    case "exit":
      threads.delete(tid);
      break;
    case "error":
      fatal(`thread ${tid}: ${m.error}`);
      break;
  }
}

function readError() {
  const len = x.tw_error(world, 0, 0) >>> 0;
  if (len === 0) return "";
  const ptr = x.tw_alloc(len) >>> 0;
  if (ptr === 0) return "the world failed, and its error text could not be read";
  try {
    x.tw_error(world, ptr, len);
    return readString(ptr, len);
  } finally {
    x.tw_dealloc(ptr, len);
  }
}

function poll() {
  if (finished) return;
  try {
    if (x.tw_poll(world, statusPtr) !== 0) return;
    const v = view();
    const state = v.getUint32(statusPtr, true);
    const done = v.getUint32(statusPtr + 4, true);
    const total = v.getUint32(statusPtr + 8, true);
    const error = state === STATE_FAILED ? readError() : "";
    const last = lastStatus;
    if (
      !last ||
      last.state !== state ||
      last.done !== done ||
      last.total !== total ||
      last.error !== error
    ) {
      lastStatus = { state, done, total, error };
      toPage({ t: "status", state, done, total, error });
    }
    if (state === STATE_STOPPED || state === STATE_FAILED) {
      finished = true;
      clearInterval(pollTimer);
      pollTimer = 0;
    }
  } catch (e) {
    fatal(e);
  }
}

function writeToWorld(data) {
  if (!(data instanceof ArrayBuffer) || data.byteLength === 0) return;
  const len = data.byteLength;
  if (len > writeCap) {
    if (writePtr) x.tw_dealloc(writePtr, writeCap);
    writePtr = 0;
    const cap = Math.max(len, writeCap * 2, WRITE_MIN);
    writeCap = 0;
    const ptr = x.tw_alloc(cap) >>> 0;
    if (ptr === 0) throw new Error("the world could not allocate a write buffer");
    writePtr = ptr;
    writeCap = cap;
  }
  new Uint8Array(memory.buffer, writePtr, len).set(new Uint8Array(data));
  x.tw_write(world, writePtr, len);
}

function applyPage(m) {
  if (!m || typeof m !== "object") return;
  try {
    switch (m.t) {
      case "write":
        writeToWorld(m.data);
        break;
      case "pause":
        x.tw_set_paused(world, m.on ? 1 : 0);
        break;
      case "save":
        x.tw_save(world);
        break;
      case "stop":
        x.tw_stop(world);
        break;
    }
  } catch (e) {
    fatal(e);
  }
}

function allocAligned(len) {
  const raw = x.tw_alloc(len + 3) >>> 0;
  if (raw === 0) throw new Error("the world module is out of memory");
  return (raw + 3) & ~3;
}

function withText(text, f) {
  const encoded = encoder.encode(String(text));
  const ptr = x.tw_alloc(encoded.length) >>> 0;
  if (ptr === 0) throw new Error("the world module is out of memory");
  new Uint8Array(memory.buffer, ptr, encoded.length).set(encoded);
  try {
    return f(ptr, encoded.length);
  } finally {
    x.tw_dealloc(ptr, encoded.length);
  }
}

function textOf(f) {
  const len = f(0, 0) >>> 0;
  if (len === 0) return "";
  const ptr = x.tw_alloc(len) >>> 0;
  if (ptr === 0) return "";
  try {
    f(ptr, len);
    return readString(ptr, len);
  } finally {
    x.tw_dealloc(ptr, len);
  }
}

function openLocator(config) {
  const locator = withText(config, (ptr, len) => x.tw_locator_new(ptr, len)) >>> 0;
  if (locator === 0) throw new Error("the world module refused the locator options");
  const result = allocAligned(16);
  let wanted = null;
  let running = 0;
  return {
    message(m) {
      if (m.t === "locate") {
        wanted = m;
        running = 0;
      } else if (m.t === "cancel") {
        x.tw_locate_cancel(locator);
        wanted = null;
        running = 0;
      }
    },
    poll() {
      if (wanted) {
        const { query, dimension, job } = wanted;
        const { x: ox, y: oy, z: oz } = wanted;
        const code = withText(query, (ptr, len) => x.tw_locate_start(locator, ptr, len, dimension, ox, oy, oz));
        if (code !== 0) return;
        wanted = null;
        running = job;
      }
      if (running === 0) return;
      const code = x.tw_locate_poll(locator, result);
      if (code === LOCATE_PENDING) return;
      if (code < 0) throw new Error(textOf((ptr, len) => x.tw_locator_error(locator, ptr, len)) || "the search failed");
      const v = view();
      const at = (i) => v.getInt32(result + i * 4, true);
      toPage({ t: "located", job: running, code, x: at(0), y: at(1), z: at(2), checked: at(3) });
      running = 0;
    },
  };
}

function openSurface(config) {
  const surface = withText(config, (ptr, len) => x.tw_surface_new(ptr, len)) >>> 0;
  if (surface === 0) throw new Error("the world module refused the surface options");
  const tile = allocAligned(16);
  let out = 0;
  let cap = 0;
  let waiting = 0;
  let named = false;
  return {
    message(m) {
      if (m.t !== "tile") return;
      const points = m.size * m.size;
      if (points > cap) {
        out = allocAligned(points * 4);
        cap = points;
      }
      if (x.tw_surface_request(surface, m.x, m.z, m.step, m.size) !== 0) {
        throw new Error("the world module refused a tile");
      }
      waiting++;
    },
    poll() {
      while (waiting > 0) {
        const code = x.tw_surface_poll(surface, tile, out, cap);
        if (code === 0) return;
        if (code < 0) throw new Error(textOf((ptr, len) => x.tw_surface_error(surface, ptr, len)) || "the surface failed");
        waiting--;
        if (!named) {
          named = true;
          const names = [];
          for (;;) {
            const name = textOf((ptr, len) => x.tw_surface_biome(surface, names.length, ptr, len));
            if (name === "") break;
            names.push(name);
          }
          toPage({ t: "biomes", names });
        }
        const v = view();
        const size = v.getUint32(tile + 12, true);
        const points = new Uint8Array(memory.buffer, out, size * size * 4).slice().buffer;
        toPage(
          {
            t: "tile",
            x: v.getInt32(tile, true),
            z: v.getInt32(tile + 4, true),
            step: v.getUint32(tile + 8, true),
            size,
            points,
          },
          [points],
        );
      }
    },
  };
}

function runQuery(query, queued) {
  const guarded = (f) => (arg) => {
    if (finished) return;
    try {
      f(arg);
    } catch (e) {
      fatal(e);
    }
  };
  const message = guarded((m) => {
    if (m && typeof m === "object") query.message(m);
  });
  for (const m of queued) message(m);
  queued.length = 0;
  self.onmessage = (e) => message(e.data);
  if (!finished) pollTimer = setInterval(guarded(() => query.poll()), POLL_MS);
}

async function runControl(start) {
  role = "control";
  label = "main";
  const queued = [];
  self.onmessage = (e) => queued.push(e.data);
  let query = null;

  try {
    const binary = await loadModule(start.cache, start.url);
    const limits = memoryImport(binary);
    if (!limits.shared) throw new Error("the world module's memory is not shared");
    if (limits.memory64) throw new Error("the world module uses a 64-bit memory");
    if (limits.maximum === undefined) throw new Error("the world module's memory has no maximum");
    compiled = await WebAssembly.compile(binary);
    memory = new WebAssembly.Memory({
      initial: limits.initial,
      maximum: limits.maximum,
      shared: true,
    });
    counter = new Int32Array(new SharedArrayBuffer(4));

    await startFs(start.data);
    const link = connectFs();
    rpc = clientFor(link.port, link.block);

    const instance = await WebAssembly.instantiate(compiled, importsFor(compiled));
    x = instance.exports;
    if (typeof x._initialize === "function") x._initialize();
    const abi = x.tw_abi_version() >>> 0;
    if (abi !== ABI_VERSION) {
      throw new Error(`the world module speaks version ${abi}, this page expects ${ABI_VERSION}`);
    }

    if (start.mode === "locate") {
      query = openLocator(start.config);
    } else if (start.mode === "surface") {
      query = openSurface(start.config);
    } else {
      statusPtr = allocAligned(16);
      world = withText(start.config, (ptr, len) => x.tw_start(ptr, len)) >>> 0;
      if (world === 0) throw new Error("the world refused its configuration");
    }
  } catch (e) {
    queued.length = 0;
    self.onmessage = null;
    fatal(e);
    return;
  }

  if (query) {
    runQuery(query, queued);
    return;
  }

  for (const m of queued) applyPage(m);
  queued.length = 0;
  self.onmessage = (e) => applyPage(e.data);

  poll();
  if (!finished) pollTimer = setInterval(poll, POLL_MS);
}

async function runThread(m) {
  role = "thread";
  label = `thread ${m.tid}`;
  self.onmessage = null;
  try {
    memory = m.memory;
    counter = new Int32Array(m.counter);
    rpc = clientFor(m.port, m.block);
    const instance = await WebAssembly.instantiate(m.module, importsFor(m.module));
    instance.exports.wasi_thread_start(m.tid, m.arg);
    consoleFlush();
    self.postMessage({ t: "exit", tid: m.tid });
  } catch (e) {
    consoleFlush();
    complain(e);
    self.postMessage({ t: "error", error: describe(e) });
  }
  self.close();
}

class Errno {
  constructor(code) {
    this.code = code;
  }
}

const failWith = (code) => {
  throw new Errno(code);
};

let opfsRoot = null;
let memRoot = null;
let chain = Promise.resolve();

const fds = new Map();

const openFiles = new Map();

const dirCache = new Map();

let scratchBuf = new Uint8Array(0);

function scratch(len) {
  if (scratchBuf.length < len) {
    scratchBuf = new Uint8Array(Math.max(len, scratchBuf.length * 2));
  }
  return scratchBuf.subarray(0, len);
}

const memTime = Date.now();

function errnoOf(e) {
  if (e instanceof Errno) return e.code;
  switch (e && e.name) {
    case "NotFoundError":
      return E.NOENT;
    case "TypeMismatchError":
      return E.NOTDIR;
    case "NoModificationAllowedError":
      return E.BUSY;
    case "InvalidModificationError":
      return E.NOTEMPTY;
    case "QuotaExceededError":
      return E.NOSPC;
    case "NotAllowedError":
    case "SecurityError":
      return E.ACCES;
    case "TypeError":
      return E.INVAL;
  }
  complain(e);
  return E.IO;
}

function inode(key) {
  let h = 0x811c9dc5;
  for (let i = 0; i < key.length; i++) {
    h ^= key.charCodeAt(i);
    h = Math.imul(h, 0x01000193);
  }
  return BigInt((h >>> 0) + 1);
}

function buildTree(packed) {
  const root = { kind: "dir", children: new Map() };
  const all = new Uint8Array(packed);
  const v = new DataView(packed);
  let at = 0;
  while (at < all.length) {
    if (at + 4 > all.length) throw new Error("the packed data ends inside a record");
    const pathLen = v.getUint32(at, true);
    at += 4;
    if (at + pathLen + 4 > all.length) throw new Error("the packed data ends inside a record");
    const path = decoder.decode(all.subarray(at, at + pathLen));
    at += pathLen;
    const len = v.getUint32(at, true);
    at += 4;
    if (at + len > all.length) throw new Error("the packed data ends inside a record");
    const content = all.subarray(at, at + len);
    at += len;

    const parts = path.split("/").filter((part) => part !== "" && part !== ".");
    if (parts.length === 0) continue;
    let dir = root;
    for (let i = 0; i < parts.length - 1; i++) {
      let next = dir.children.get(parts[i]);
      if (!next) {
        next = { kind: "dir", children: new Map() };
        dir.children.set(parts[i], next);
      }
      if (next.kind !== "dir") throw new Error(`the packed data has ${path} under a file`);
      dir = next;
    }
    dir.children.set(parts[parts.length - 1], { kind: "file", bytes: content });
  }
  return root;
}

const keyOf = (comps) => comps.join("/");
const isMem = (comps) => comps.length > 0 && comps[0] === "data";

function getFd(fd) {
  const entry = fds.get(fd);
  if (!entry) failWith(E.BADF);
  return entry;
}

function allocFd(entry) {
  let fd = 4;
  while (fds.has(fd)) fd++;
  fds.set(fd, entry);
  return fd;
}

function resolve(dirfd, ptr, len) {
  const base = getFd(dirfd);
  if (base.kind !== "dir" && base.kind !== "mdir") failWith(E.NOTDIR);
  const text = readString(ptr, len);
  if (text.includes("\0")) failWith(E.INVAL);
  const comps = base.comps.slice();
  for (const part of text.split("/")) {
    if (part === "" || part === ".") continue;
    if (part === "..") {
      if (comps.length === 0) failWith(E.NOTCAPABLE);
      comps.pop();
    } else {
      comps.push(part);
    }
  }
  return comps;
}

function memNode(comps) {
  let node = memRoot;
  for (let i = 1; i < comps.length; i++) {
    if (node.kind !== "dir") failWith(E.NOTDIR);
    node = node.children.get(comps[i]);
    if (!node) return null;
  }
  return node;
}

async function dirHandle(comps) {
  if (comps.length === 0) return opfsRoot;
  const key = keyOf(comps);
  const hit = dirCache.get(key);
  if (hit) return hit;
  const parent = await dirHandle(comps.slice(0, -1));
  let handle;
  try {
    handle = await parent.getDirectoryHandle(comps[comps.length - 1]);
  } catch (e) {
    if (e && e.name === "TypeMismatchError") failWith(E.NOTDIR);
    throw e;
  }
  dirCache.set(key, handle);
  return handle;
}

async function childOf(parent, name) {
  try {
    return { kind: "file", handle: await parent.getFileHandle(name), parent, name };
  } catch (e) {
    if (e && e.name === "NotFoundError") return null;
    if (!e || e.name !== "TypeMismatchError") throw e;
  }
  return { kind: "dir", handle: await parent.getDirectoryHandle(name), parent, name };
}

async function entryAt(comps) {
  if (comps.length === 0) return { kind: "dir", handle: opfsRoot, parent: null, name: "" };
  const parent = await dirHandle(comps.slice(0, -1));
  return childOf(parent, comps[comps.length - 1]);
}

async function fileHandleAt(comps) {
  const parent = await dirHandle(comps.slice(0, -1));
  return parent.getFileHandle(comps[comps.length - 1]);
}

async function acquire(key, comps, handle) {
  const held = openFiles.get(key);
  if (held) {
    held.refs++;
    return held;
  }
  const file = await handle.getFile();
  const access = await handle.createSyncAccessHandle();
  const rec = { key, comps, handle, access, refs: 1, mtime: file.lastModified };
  openFiles.set(key, rec);
  return rec;
}

function closeAccess(rec) {
  const access = rec.access;
  if (!access) return;
  rec.access = null;
  try {
    access.flush();
  } finally {
    access.close();
  }
}

function release(rec) {
  rec.refs--;
  if (rec.refs > 0) return;
  if (openFiles.get(rec.key) === rec) openFiles.delete(rec.key);
  closeAccess(rec);
}

function detach(key) {
  const rec = openFiles.get(key);
  if (!rec) return;
  openFiles.delete(key);
  closeAccess(rec);
}

function liveAccess(rec) {
  if (!rec.access) failWith(E.IO);
  return rec.access;
}

function putFilestat(ptr, stat, key) {
  new Uint8Array(memory.buffer, ptr, 64).fill(0);
  const v = view();
  const time = BigInt(Math.floor(stat.ms)) * 1000000n;
  v.setBigUint64(ptr, stat.dev, true);
  v.setBigUint64(ptr + 8, inode(key), true);
  v.setUint8(ptr + 16, stat.type);
  v.setBigUint64(ptr + 24, 1n, true);
  v.setBigUint64(ptr + 32, BigInt(stat.size), true);
  v.setBigUint64(ptr + 40, time, true);
  v.setBigUint64(ptr + 48, time, true);
  v.setBigUint64(ptr + 56, time, true);
}

function memStat(node) {
  if (node.kind === "dir") return { dev: 1n, type: FILETYPE_DIRECTORY, size: 0, ms: memTime };
  return { dev: 1n, type: FILETYPE_REGULAR_FILE, size: node.bytes.length, ms: memTime };
}

async function opfsStat(found, key) {
  if (found.kind === "dir") return { dev: 0n, type: FILETYPE_DIRECTORY, size: 0, ms: 0 };
  const rec = openFiles.get(key);
  if (rec && rec.access) {
    return { dev: 0n, type: FILETYPE_REGULAR_FILE, size: rec.access.getSize(), ms: rec.mtime };
  }
  const file = await found.handle.getFile();
  return { dev: 0n, type: FILETYPE_REGULAR_FILE, size: file.size, ms: file.lastModified };
}

function filetypeOf(entry) {
  switch (entry.kind) {
    case "stdio":
      return FILETYPE_CHARACTER_DEVICE;
    case "dir":
    case "mdir":
      return FILETYPE_DIRECTORY;
    default:
      return FILETYPE_REGULAR_FILE;
  }
}

function readIovs(entry, iovs, count, at) {
  let total = 0;
  for (let i = 0; i < count; i++) {
    const v = view();
    const ptr = v.getUint32(iovs + i * 8, true);
    const len = v.getUint32(iovs + i * 8 + 4, true);
    if (len === 0) continue;
    let n;
    if (entry.kind === "mfile") {
      const src = entry.node.bytes;
      const from = Math.min(at, src.length);
      const to = Math.min(at + len, src.length);
      n = to - from;
      bytes().set(src.subarray(from, to), ptr);
    } else {
      const access = liveAccess(entry.rec);
      const tmp = scratch(len);
      n = access.read(tmp, { at });
      bytes().set(tmp.subarray(0, n), ptr);
    }
    at += n;
    total += n;
    if (n < len) break;
  }
  return total;
}

function writeIovs(entry, iovs, count, at) {
  const access = liveAccess(entry.rec);
  let total = 0;
  for (let i = 0; i < count; i++) {
    const v = view();
    const ptr = v.getUint32(iovs + i * 8, true);
    const len = v.getUint32(iovs + i * 8 + 4, true);
    if (len === 0) continue;
    const tmp = scratch(len);
    tmp.set(new Uint8Array(memory.buffer, ptr, len));
    let done = 0;
    while (done < len) {
      const n = access.write(tmp.subarray(done, len), { at: at + done });
      if (!(n > 0)) failWith(E.IO);
      done += n;
    }
    at += len;
    total += len;
  }
  if (total > 0) entry.rec.mtime = Date.now();
  return total;
}

function checkReadable(entry) {
  if (entry.kind === "dir" || entry.kind === "mdir") failWith(E.ISDIR);
  if (entry.kind !== "file" && entry.kind !== "mfile") failWith(E.BADF);
}

function checkWritable(entry) {
  if (entry.kind === "dir" || entry.kind === "mdir") failWith(E.ISDIR);
  if (entry.kind !== "file") failWith(E.BADF);
}

async function writeWhole(handle, data) {
  const access = await handle.createSyncAccessHandle();
  try {
    access.truncate(0);
    let done = 0;
    while (done < data.length) {
      const n = access.write(data.subarray(done), { at: done });
      if (!(n > 0)) failWith(E.IO);
      done += n;
    }
    access.flush();
  } finally {
    access.close();
  }
}

async function readWhole(handle) {
  return new Uint8Array(await (await handle.getFile()).arrayBuffer());
}

async function isEmptyDir(handle) {
  for await (const _name of handle.keys()) return false;
  return true;
}

async function listDir(entry) {
  const found = [];
  if (entry.kind === "mdir") {
    for (const [name, node] of entry.node.children) {
      found.push({ name, type: node.kind === "dir" ? FILETYPE_DIRECTORY : FILETYPE_REGULAR_FILE });
    }
  } else {
    const handle = await dirHandle(entry.comps);
    const atRoot = entry.comps.length === 0;
    for await (const [name, child] of handle.entries()) {
      if (atRoot && name === "data") continue;
      found.push({
        name,
        type: child.kind === "file" ? FILETYPE_REGULAR_FILE : FILETYPE_DIRECTORY,
      });
    }
    if (atRoot) found.push({ name: "data", type: FILETYPE_DIRECTORY });
  }
  found.sort((p, q) => (p.name < q.name ? -1 : p.name > q.name ? 1 : 0));
  const base = keyOf(entry.comps);
  return found.map((e) => ({
    name: encoder.encode(e.name),
    type: e.type,
    ino: inode(base === "" ? e.name : `${base}/${e.name}`),
  }));
}

async function moveFile(src, dstParent, dstName) {
  if (typeof src.handle.move === "function") {
    try {
      await src.handle.move(dstParent, dstName);
      return await dstParent.getFileHandle(dstName);
    } catch (e) {
      if ((await childOf(src.parent, src.name)) === null) throw e;
    }
  }
  const data = await readWhole(src.handle);
  const target = await dstParent.getFileHandle(dstName, { create: true });
  await writeWhole(target, data);
  await src.parent.removeEntry(src.name);
  return target;
}

async function copyDir(from, parent, name) {
  const to = await parent.getDirectoryHandle(name, { create: true });
  for await (const [childName, child] of from.entries()) {
    if (child.kind === "file") {
      const data = await readWhole(child);
      await writeWhole(await to.getFileHandle(childName, { create: true }), data);
    } else {
      await copyDir(child, to, childName);
    }
  }
}

async function moveDir(src, dstParent, dstName) {
  if (typeof src.handle.move === "function") {
    try {
      await src.handle.move(dstParent, dstName);
      return;
    } catch (e) {
      if ((await childOf(src.parent, src.name)) === null) throw e;
    }
  }
  await copyDir(src.handle, dstParent, dstName);
  await src.parent.removeEntry(src.name, { recursive: true });
}

async function renameFile(src, fromKey, dstParent, dstName, to, toKey) {
  const rec = openFiles.get(fromKey);
  if (rec) closeAccess(rec);
  let moved;
  try {
    moved = await moveFile(src, dstParent, dstName);
  } catch (e) {
    if (rec) {
      try {
        rec.access = await rec.handle.createSyncAccessHandle();
      } catch (reopen) {
        complain(`could not reopen ${fromKey} after a failed rename:`, reopen);
      }
    }
    throw e;
  }
  if (!rec) return;
  openFiles.delete(fromKey);
  rec.key = toKey;
  rec.comps = to;
  rec.handle = moved;
  openFiles.set(toKey, rec);
  rec.access = await moved.createSyncAccessHandle();
}

async function renameDir(src, from, fromKey, dstParent, dstName, to, toKey) {
  const prefix = `${fromKey}/`;
  const moving = [];
  for (const rec of openFiles.values()) if (rec.key.startsWith(prefix)) moving.push(rec);
  for (const rec of moving) closeAccess(rec);
  try {
    await moveDir(src, dstParent, dstName);
  } catch (e) {
    dirCache.clear();
    for (const rec of moving) {
      try {
        rec.access = await rec.handle.createSyncAccessHandle();
      } catch (reopen) {
        complain(`could not reopen ${rec.key} after a failed rename:`, reopen);
      }
    }
    throw e;
  }
  dirCache.clear();

  for (const rec of moving) {
    openFiles.delete(rec.key);
    rec.comps = to.concat(rec.comps.slice(from.length));
    rec.key = keyOf(rec.comps);
  }
  for (const rec of moving) openFiles.set(rec.key, rec);
  for (const entry of fds.values()) {
    if (entry.kind !== "dir") continue;
    const key = keyOf(entry.comps);
    if (key === fromKey || key.startsWith(prefix)) {
      entry.comps = to.concat(entry.comps.slice(from.length));
      entry.list = null;
    }
  }

  let firstError = null;
  for (const rec of moving) {
    try {
      rec.handle = await fileHandleAt(rec.comps);
      rec.access = await rec.handle.createSyncAccessHandle();
    } catch (e) {
      if (!firstError) firstError = e;
    }
  }
  if (firstError) throw firstError;
}

const fsOps = {
  prestatGet(fd, out) {
    if (fd !== 3) return E.BADF;
    const v = view();
    v.setUint32(out, 0, true);
    v.setUint32(out + 4, 1, true);
    return E.SUCCESS;
  },

  prestatDirName(fd, ptr, len) {
    if (fd !== 3) return E.BADF;
    if (len < 1) return E.NAMETOOLONG;
    bytes()[ptr] = 0x2f;
    return E.SUCCESS;
  },

  fdstatGet(fd, out) {
    const entry = getFd(fd);
    new Uint8Array(memory.buffer, out, 24).fill(0);
    const v = view();
    v.setUint8(out, filetypeOf(entry));
    v.setUint16(out + 2, entry.append ? FDFLAG_APPEND : 0, true);
    v.setBigUint64(out + 8, ALL_RIGHTS, true);
    v.setBigUint64(out + 16, ALL_RIGHTS, true);
    return E.SUCCESS;
  },

  fdstatSetFlags(fd, flags) {
    const entry = getFd(fd);
    entry.append = (flags & FDFLAG_APPEND) !== 0;
    return E.SUCCESS;
  },

  filestatGet(fd, out) {
    const entry = getFd(fd);
    switch (entry.kind) {
      case "stdio":
        putFilestat(
          out,
          { dev: 2n, type: FILETYPE_CHARACTER_DEVICE, size: 0, ms: 0 },
          `<stdio ${fd}>`,
        );
        return E.SUCCESS;
      case "dir":
        putFilestat(out, { dev: 0n, type: FILETYPE_DIRECTORY, size: 0, ms: 0 }, keyOf(entry.comps));
        return E.SUCCESS;
      case "mdir":
      case "mfile":
        putFilestat(out, memStat(entry.node), keyOf(entry.comps));
        return E.SUCCESS;
      case "file": {
        const access = liveAccess(entry.rec);
        putFilestat(
          out,
          { dev: 0n, type: FILETYPE_REGULAR_FILE, size: access.getSize(), ms: entry.rec.mtime },
          entry.rec.key,
        );
        return E.SUCCESS;
      }
    }
    return E.BADF;
  },

  filestatSetSize(fd, size) {
    const entry = getFd(fd);
    checkWritable(entry);
    const len = Number(size);
    if (!(len >= 0)) return E.INVAL;
    liveAccess(entry.rec).truncate(len);
    entry.rec.mtime = Date.now();
    return E.SUCCESS;
  },

  close(fd) {
    const entry = getFd(fd);
    if (fd <= 3) return E.SUCCESS;
    fds.delete(fd);
    if (entry.kind === "file") release(entry.rec);
    return E.SUCCESS;
  },

  read(fd, iovs, count, out) {
    const entry = getFd(fd);
    if (entry.kind === "stdio") {
      view().setUint32(out, 0, true);
      return E.SUCCESS;
    }
    checkReadable(entry);
    const n = readIovs(entry, iovs, count, entry.pos);
    entry.pos += n;
    view().setUint32(out, n, true);
    return E.SUCCESS;
  },

  pread(fd, iovs, count, out, offset) {
    const entry = getFd(fd);
    checkReadable(entry);
    const at = Number(offset);
    if (!(at >= 0)) return E.INVAL;
    view().setUint32(out, readIovs(entry, iovs, count, at), true);
    return E.SUCCESS;
  },

  write(fd, iovs, count, out) {
    const entry = getFd(fd);
    checkWritable(entry);
    if (entry.append) entry.pos = liveAccess(entry.rec).getSize();
    const n = writeIovs(entry, iovs, count, entry.pos);
    entry.pos += n;
    view().setUint32(out, n, true);
    return E.SUCCESS;
  },

  pwrite(fd, iovs, count, out, offset) {
    const entry = getFd(fd);
    checkWritable(entry);
    const at = Number(offset);
    if (!(at >= 0)) return E.INVAL;
    view().setUint32(out, writeIovs(entry, iovs, count, at), true);
    return E.SUCCESS;
  },

  seek(fd, whence, out, offset) {
    const entry = getFd(fd);
    if (entry.kind === "stdio") return E.SPIPE;
    if (entry.kind !== "file" && entry.kind !== "mfile") return E.BADF;
    let base;
    switch (whence) {
      case 0:
        base = 0;
        break;
      case 1:
        base = entry.pos;
        break;
      case 2:
        base =
          entry.kind === "file" ? liveAccess(entry.rec).getSize() : entry.node.bytes.length;
        break;
      default:
        return E.INVAL;
    }
    const pos = base + Number(offset);
    if (!(pos >= 0)) return E.INVAL;
    entry.pos = pos;
    view().setBigUint64(out, BigInt(pos), true);
    return E.SUCCESS;
  },

  tell(fd, out) {
    const entry = getFd(fd);
    if (entry.kind === "stdio") return E.SPIPE;
    if (entry.kind !== "file" && entry.kind !== "mfile") return E.BADF;
    view().setBigUint64(out, BigInt(entry.pos), true);
    return E.SUCCESS;
  },

  sync(fd) {
    const entry = getFd(fd);
    if (entry.kind === "file") liveAccess(entry.rec).flush();
    return E.SUCCESS;
  },

  async readdir(fd, buf, bufLen, usedPtr, cookie) {
    const entry = getFd(fd);
    if (entry.kind !== "dir" && entry.kind !== "mdir") return E.NOTDIR;
    const start = Number(cookie);
    if (!(start >= 0)) return E.INVAL;
    if (start === 0 || !entry.list) entry.list = await listDir(entry);
    const list = entry.list;

    const head = new Uint8Array(24);
    const headView = new DataView(head.buffer);
    let used = 0;
    for (let i = start; i < list.length && used < bufLen; i++) {
      const item = list[i];
      head.fill(0);
      headView.setBigUint64(0, BigInt(i + 1), true);
      headView.setBigUint64(8, item.ino, true);
      headView.setUint32(16, item.name.length, true);
      headView.setUint8(20, item.type);
      const all = bytes();
      const headPart = Math.min(24, bufLen - used);
      all.set(head.subarray(0, headPart), buf + used);
      used += headPart;
      const namePart = Math.min(item.name.length, bufLen - used);
      all.set(item.name.subarray(0, namePart), buf + used);
      used += namePart;
    }
    view().setUint32(usedPtr, used, true);
    return E.SUCCESS;
  },

  async pathOpen(dirfd, _dirflags, path, len, oflags, fdflags, out) {
    const comps = resolve(dirfd, path, len);
    const key = keyOf(comps);
    const create = (oflags & O_CREAT) !== 0;
    const exclusive = (oflags & O_EXCL) !== 0;
    const directory = (oflags & O_DIRECTORY) !== 0;
    const truncate = (oflags & O_TRUNC) !== 0;
    const append = (fdflags & FDFLAG_APPEND) !== 0;
    let entry;

    if (isMem(comps)) {
      const node = memNode(comps);
      if (!node) return create ? E.ROFS : E.NOENT;
      if (create && exclusive) return E.EXIST;
      if (node.kind === "dir") {
        if (truncate) return E.ISDIR;
        entry = { kind: "mdir", comps, node, pos: 0, append: false, list: null };
      } else {
        if (directory) return E.NOTDIR;
        if (truncate || append) return E.ROFS;
        entry = { kind: "mfile", comps, node, pos: 0, append: false };
      }
    } else {
      const found = await entryAt(comps);
      if (found && create && exclusive) return E.EXIST;
      if (found && found.kind === "dir") {
        if (truncate) return E.ISDIR;
        entry = { kind: "dir", comps, pos: 0, append: false, list: null };
      } else {
        if (directory) {
          if (found) return E.NOTDIR;
          return create ? E.INVAL : E.NOENT;
        }
        let handle;
        if (found) {
          handle = found.handle;
        } else {
          if (!create) return E.NOENT;
          const parent = await dirHandle(comps.slice(0, -1));
          handle = await parent.getFileHandle(comps[comps.length - 1], { create: true });
        }
        const rec = await acquire(key, comps, handle);
        if (truncate) {
          try {
            rec.access.truncate(0);
            rec.mtime = Date.now();
          } catch (e) {
            release(rec);
            throw e;
          }
        }
        entry = { kind: "file", rec, pos: 0, append };
      }
    }

    const fd = allocFd(entry);
    view().setUint32(out, fd, true);
    return E.SUCCESS;
  },

  async pathFilestatGet(dirfd, _flags, path, len, out) {
    const comps = resolve(dirfd, path, len);
    const key = keyOf(comps);
    if (isMem(comps)) {
      const node = memNode(comps);
      if (!node) return E.NOENT;
      putFilestat(out, memStat(node), key);
      return E.SUCCESS;
    }
    const found = await entryAt(comps);
    if (!found) return E.NOENT;
    const stat = await opfsStat(found, key);
    putFilestat(out, stat, key);
    return E.SUCCESS;
  },

  async pathCreateDirectory(dirfd, path, len) {
    const comps = resolve(dirfd, path, len);
    if (isMem(comps)) return memNode(comps) ? E.EXIST : E.ROFS;
    if (comps.length === 0) return E.EXIST;
    const parent = await dirHandle(comps.slice(0, -1));
    const name = comps[comps.length - 1];
    if (await childOf(parent, name)) return E.EXIST;
    await parent.getDirectoryHandle(name, { create: true });
    return E.SUCCESS;
  },

  async pathRemoveDirectory(dirfd, path, len) {
    const comps = resolve(dirfd, path, len);
    if (isMem(comps)) return memNode(comps) ? E.ROFS : E.NOENT;
    if (comps.length === 0) return E.BUSY;
    const found = await entryAt(comps);
    if (!found) return E.NOENT;
    if (found.kind !== "dir") return E.NOTDIR;
    if (!(await isEmptyDir(found.handle))) return E.NOTEMPTY;
    await found.parent.removeEntry(found.name);
    dirCache.clear();
    return E.SUCCESS;
  },

  async pathUnlinkFile(dirfd, path, len) {
    const comps = resolve(dirfd, path, len);
    if (isMem(comps)) {
      const node = memNode(comps);
      if (!node) return E.NOENT;
      return node.kind === "dir" ? E.ISDIR : E.ROFS;
    }
    if (comps.length === 0) return E.ISDIR;
    const found = await entryAt(comps);
    if (!found) return E.NOENT;
    if (found.kind === "dir") return E.ISDIR;
    detach(keyOf(comps));
    await found.parent.removeEntry(found.name);
    return E.SUCCESS;
  },

  async pathRename(fd, path, len, newFd, newPath, newLen) {
    const from = resolve(fd, path, len);
    const to = resolve(newFd, newPath, newLen);
    if (isMem(from) || isMem(to)) return E.ROFS;
    if (from.length === 0 || to.length === 0) return E.BUSY;
    const fromKey = keyOf(from);
    const toKey = keyOf(to);
    const src = await entryAt(from);
    if (!src) return E.NOENT;
    if (fromKey === toKey) return E.SUCCESS;
    if (toKey.startsWith(`${fromKey}/`)) return E.INVAL;

    const dstParent = await dirHandle(to.slice(0, -1));
    const dstName = to[to.length - 1];
    const dst = await childOf(dstParent, dstName);

    if (src.kind === "file") {
      if (dst && dst.kind === "dir") return E.ISDIR;
      if (dst) {
        detach(toKey);
        await dstParent.removeEntry(dstName);
      }
      await renameFile(src, fromKey, dstParent, dstName, to, toKey);
      return E.SUCCESS;
    }

    if (dst && dst.kind === "file") return E.NOTDIR;
    if (dst) {
      if (!(await isEmptyDir(dst.handle))) return E.NOTEMPTY;
      await dstParent.removeEntry(dstName);
      dirCache.clear();
    }
    await renameDir(src, from, fromKey, dstParent, dstName, to, toKey);
    return E.SUCCESS;
  },
};

function dispatch(client) {
  const s = client.i32;
  Atomics.load(s, 0);
  const a = (k) => s[3 + k] >>> 0;
  const wide = client.b64[0];
  switch (s[1]) {
    case OP_PRESTAT_GET:
      return fsOps.prestatGet(a(0), a(1));
    case OP_PRESTAT_DIR_NAME:
      return fsOps.prestatDirName(a(0), a(1), a(2));
    case OP_FDSTAT_GET:
      return fsOps.fdstatGet(a(0), a(1));
    case OP_FDSTAT_SET_FLAGS:
      return fsOps.fdstatSetFlags(a(0), a(1));
    case OP_FILESTAT_GET:
      return fsOps.filestatGet(a(0), a(1));
    case OP_FILESTAT_SET_SIZE:
      return fsOps.filestatSetSize(a(0), wide);
    case OP_CLOSE:
      return fsOps.close(a(0));
    case OP_READ:
      return fsOps.read(a(0), a(1), a(2), a(3));
    case OP_PREAD:
      return fsOps.pread(a(0), a(1), a(2), a(3), wide);
    case OP_WRITE:
      return fsOps.write(a(0), a(1), a(2), a(3));
    case OP_PWRITE:
      return fsOps.pwrite(a(0), a(1), a(2), a(3), wide);
    case OP_SEEK:
      return fsOps.seek(a(0), a(1), a(2), wide);
    case OP_TELL:
      return fsOps.tell(a(0), a(1));
    case OP_SYNC:
      return fsOps.sync(a(0));
    case OP_READDIR:
      return fsOps.readdir(a(0), a(1), a(2), a(3), wide);
    case OP_PATH_OPEN:
      return fsOps.pathOpen(a(0), a(1), a(2), a(3), a(4), a(5), a(6));
    case OP_PATH_FILESTAT_GET:
      return fsOps.pathFilestatGet(a(0), a(1), a(2), a(3), a(4));
    case OP_PATH_CREATE_DIRECTORY:
      return fsOps.pathCreateDirectory(a(0), a(1), a(2));
    case OP_PATH_REMOVE_DIRECTORY:
      return fsOps.pathRemoveDirectory(a(0), a(1), a(2));
    case OP_PATH_UNLINK_FILE:
      return fsOps.pathUnlinkFile(a(0), a(1), a(2));
    case OP_PATH_RENAME:
      return fsOps.pathRename(a(0), a(1), a(2), a(3), a(4), a(5));
  }
  return E.NOSYS;
}

async function answer(client) {
  let result;
  try {
    result = await dispatch(client);
  } catch (e) {
    result = errnoOf(e);
  }
  if (typeof result !== "number") result = E.IO;
  const s = client.i32;
  s[2] = result;
  Atomics.store(s, 0, RPC_DONE);
  Atomics.notify(s, 0);
}

function addClient(port, block) {
  const client = clientFor(port, block);
  port.onmessage = () => {
    const job = () => answer(client);
    chain = chain.then(job, job);
  };
}

async function runFs(m) {
  role = "fs";
  label = "fs";
  memory = m.memory;
  self.onmessage = (e) => {
    const c = e.data;
    if (c && c.t === "client") addClient(c.port, c.block);
  };
  chain = (async () => {
    memRoot = buildTree(m.data instanceof ArrayBuffer ? m.data : new ArrayBuffer(0));
    const top = await navigator.storage.getDirectory();
    opfsRoot = await top.getDirectoryHandle(OPFS_DIR, { create: true });
    fds.set(0, { kind: "stdio", pos: 0, append: false });
    fds.set(1, { kind: "stdio", pos: 0, append: false });
    fds.set(2, { kind: "stdio", pos: 0, append: false });
    fds.set(3, { kind: "dir", comps: [], pos: 0, append: false, list: null });
  })();
  try {
    await chain;
    self.postMessage({ t: "ready" });
  } catch (e) {
    complain(e);
    self.postMessage({ t: "error", error: `the file system could not start: ${describe(e)}` });
  }
}

self.onmessage = (e) => {
  const m = e.data;
  const kind = m && m.t;
  if (kind === "start") {
    runControl(m);
  } else if (kind === "thread") {
    runThread(m);
  } else if (kind === "fs") {
    runFs(m);
  } else {
    self.onmessage = null;
    self.postMessage({ t: "fatal", error: "the world worker got a first message it cannot read" });
  }
};
