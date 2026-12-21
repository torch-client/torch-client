function worldRun(url, module, Base) {
  let opened = null;
  const database = () =>
    (opened ??= new Promise((resolve, reject) => {
      const ask = indexedDB.open("torch-world-files", 1);
      ask.onupgradeneeded = () => ask.result.createObjectStore("files");
      ask.onsuccess = () => resolve(ask.result);
      ask.onerror = () => reject(ask.error);
    }));
  let tail = Promise.resolve();
  const inStore = (mode, job) => {
    const run = async () => {
      const tx = (await database()).transaction("files", mode);
      return new Promise((resolve, reject) => {
        const asked = job(tx.objectStore("files"));
        tx.oncomplete = () => resolve(asked && asked.map((a) => a.result));
        tx.onabort = tx.onerror = () => reject(tx.error);
      });
    };
    const result = tail.then(run);
    tail = result.catch(() => {});
    return result;
  };
  const under = (prefix) => IDBKeyRange.bound(prefix, `${prefix}￿`);
  const filesUnder = async (prefix) => {
    const [keys, values] = await inStore("readonly", (s) => [s.getAllKeys(under(prefix)), s.getAll(under(prefix))]);
    return keys.map((key, i) => [key, values[i]]);
  };
  const keep = (files) =>
    inStore("readwrite", (s) => {
      for (const [path, data] of files) data === null ? s.delete(path) : s.put(data, path);
    });

  const define = (target, name, value) => Object.defineProperty(target, name, { value, configurable: true });
  const realCaches = window.caches;
  define(window, "crossOriginIsolated", true);
  define(window, "caches", {
    open: async (name) => (name === "torch-world" ? { match: async () => ({}) } : realCaches.open(name)),
    match: (...args) => realCaches.match(...args),
    has: (...args) => realCaches.has(...args),
    keys: () => realCaches.keys(),
    delete: (...args) => realCaches.delete(...args),
  });
  window.torchWorldSingle = "1";
  const missing = () => Object.assign(new Error("no such world"), { name: "NotFoundError" });
  const saves = {
    getDirectoryHandle: async (folder) => {
      const files = await filesUnder(`saves/${folder}/`);
      if (files.length === 0) throw missing();
      return {
        async *values() {
          for (const [, data] of files) yield { kind: "file", getFile: () => ({ size: data.byteLength }) };
        },
      };
    },
    removeEntry: (folder) => inStore("readwrite", (s) => [s.delete(under(`saves/${folder}/`))]),
  };
  const storage = navigator.storage ?? {};
  const realDirectory = storage.getDirectory?.bind(storage);
  if (!navigator.storage) define(navigator, "storage", storage);
  define(storage, "getDirectory", async () => ({
    getDirectoryHandle: async (name, options) => {
      if (name === "torch-world") return { getDirectoryHandle: async () => saves };
      return (await realDirectory()).getDirectoryHandle(name, options);
    },
  }));

  return class extends Base {
    #waiting = null;
    #started = false;
    constructor() {
      super(url);
      this.addEventListener("message", (e) => {
        if (e.data?.t !== "persist") return;
        e.stopImmediatePropagation();
        keep(e.data.files).catch((why) => console.error("the world was not saved:", why));
      });
    }
    postMessage(message, transfer) {
      if (this.#waiting) this.#waiting.push([message, transfer]);
      else if (this.#started) super.postMessage(message, transfer ?? []);
      else this.#start(message);
    }
    async #start(message) {
      this.#started = true;
      this.#waiting = [];
      try {
        const folder = JSON.parse(message.config).save_path.replace(/^\/+/, "");
        const files = await filesUnder(`${folder}/`);
        super.postMessage({ ...message, module, files }, [message.data, ...files.map((f) => f[1])]);
      } catch (e) {
        const error = `the saved world could not be read: ${e}`;
        this.dispatchEvent(new MessageEvent("message", { data: { t: "fatal", error } }));
      }
      const waiting = this.#waiting;
      this.#waiting = null;
      for (const [m, t] of waiting) super.postMessage(m, t ?? []);
    }
  };
}
