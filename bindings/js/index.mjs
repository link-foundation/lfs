const text = new TextEncoder();
const utf8 = new TextDecoder();
export const ROOT_INO = 1n;

export const Status = Object.freeze({
  Ok: 0, NotFound: 1, Exists: 2, NotEmpty: 3, NoSpace: 4, InUse: 5,
  InvalidArgument: 6, CorruptVolume: 7, ReadOnly: 8, NotDirectory: 9,
  IsDirectory: 10, Unsupported: 11, Io: 12, NameTooLong: 13, Internal: 14,
});

export class LinksFsError extends Error {
  constructor(status, message) {
    super(message);
    this.name = 'LinksFsError';
    this.status = status;
  }
}

const ops = Object.freeze({
  format: 1, open: 2, close: 3, commit: 4, stats: 5, image: 6,
  lookup: 7, getattr: 8, setattr: 9, mkdir: 10, create: 11, read: 12,
  write: 13, readdir: 14, rename: 15, unlink: 16, rmdir: 17,
  linkCreate: 18, linkUpdate: 19, linkDelete: 20, linkGet: 21,
  linkCount: 22, abandon: 23, linkPage: 24,
});

function decimal(value) {
  if (typeof value !== 'bigint' && !Number.isSafeInteger(value)) {
    throw new LinksFsError(Status.InvalidArgument, 'expected a bigint or safe integer');
  }
  return value.toString();
}

function optional(value) {
  return value == null ? undefined : decimal(value);
}

function bytes(value) {
  if (!(value instanceof Uint8Array)) {
    throw new LinksFsError(Status.InvalidArgument, 'expected a Uint8Array');
  }
  return value;
}

function wide(record, ...fields) {
  for (const field of fields) record[field] = BigInt(record[field]);
  return record;
}

function attrs(value) {
  return wide(value, 'ino', 'size', 'atime', 'mtime', 'ctime');
}

function link(value) {
  return wide(value, 'index', 'source', 'target');
}

function entry(parent, name) {
  return { parent: decimal(parent), name };
}

function pattern({ index, source, target } = {}) {
  return { index: optional(index), source: optional(source), target: optional(target) };
}

const unsupported = () => Status.Unsupported;
function memoryHost(memory) {
  const message = text.encode('host files are unavailable in the browser');
  return {
    device_open: unsupported, device_read: unsupported, device_write: unsupported,
    device_sync: unsupported, device_close: unsupported,
    device_error(ptr, capacity) {
      const bytes = message.subarray(0, capacity >>> 0);
      new Uint8Array(memory().buffer, ptr >>> 0, bytes.length).set(bytes);
      return bytes.length;
    },
  };
}

export async function instantiate(source, host = memoryHost) {
  let module;
  if (source instanceof WebAssembly.Module) {
    module = source;
  } else if (source instanceof ArrayBuffer || ArrayBuffer.isView(source)) {
    module = await WebAssembly.compile(source);
  } else {
    const response = await fetch(source);
    if (!response.ok) throw new Error(`Could not load LinksFs Wasm (HTTP ${response.status})`);
    module = await WebAssembly.compile(await response.arrayBuffer());
  }
  let wasm;
  wasm = (await WebAssembly.instantiate(module, { lfs_host: host(() => wasm.memory) })).exports;
  if (wasm.lfs_v1_version?.() !== 1 || wasm.lfs_v1_root_ino() !== ROOT_INO) {
    throw new Error('Unsupported LinksFs Wasm ABI');
  }

  function call(op, handle, request, data, binary = false) {
    const args = request === undefined ? undefined : text.encode(JSON.stringify(request));
    const argsLen = args?.length ?? 0;
    const dataLen = data?.length ?? 0;
    let argsPtr = 0;
    let dataPtr = 0;
    function put(input, len) {
      if (!len) return 0;
      const ptr = wasm.lfs_v1_alloc(len) >>> 0;
      if (!ptr) throw new LinksFsError(Status.NoSpace, 'could not allocate Wasm input');
      new Uint8Array(wasm.memory.buffer, ptr, len).set(input);
      return ptr;
    }
    try {
      argsPtr = put(args, argsLen);
      dataPtr = put(data, dataLen);
      wasm.lfs_v1_set_time(BigInt(Date.now()) * 1_000_000n);
      const status = wasm.lfs_v1_call(op, handle, argsPtr, argsLen, dataPtr, dataLen);
      const len = wasm.lfs_v1_output_len() >>> 0;
      const ptr = wasm.lfs_v1_output_ptr() >>> 0;
      const output = new Uint8Array(wasm.memory.buffer, ptr, len);
      if (status !== Status.Ok) throw new LinksFsError(status, utf8.decode(output));
      if (binary) return output.slice();
      return len ? JSON.parse(utf8.decode(output)) : undefined;
    } finally {
      wasm.lfs_v1_clear_output();
      wasm.lfs_v1_free(dataPtr, dataLen);
      wasm.lfs_v1_free(argsPtr, argsLen);
    }
  }

  const handles = new FinalizationRegistry(handle => call(ops.abandon, handle));
  const volume = handle => new Volume(call, handles, handle);
  return Object.freeze({
    format(device, options = {}, label = '') {
      const file = (typeof device === 'object' && device !== null) ? device : { size: device };
      return volume(call(ops.format, 0, {
        ...options, path: file.path, size: decimal(file.size), label,
        journalBlocks: optional(options.journalBlocks),
      }));
    },
    open(device, writable = false, overrides = {}) {
      const path = typeof device === 'string' ? device : undefined;
      return volume(call(ops.open, 0, { path, writable, overrides },
        path === undefined ? bytes(device) : undefined));
    },
  });
}

export function load(source = new URL('./links_fs.wasm', import.meta.url)) {
  return instantiate(source);
}

class Volume {
  #invoke;
  #handles;
  #handle;
  constructor(invoke, handles, handle) {
    this.#invoke = invoke;
    this.#handles = handles;
    this.#handle = handle;
    this.#handles.register(this, handle, this);
    this.links = Object.freeze(new LinkStore((...args) => this.#call(...args)));
  }

  #call(op, request, data, binary) {
    if (!this.#handle) throw new LinksFsError(Status.InvalidArgument, 'volume is closed');
    return this.#invoke(op, this.#handle, request, data, binary);
  }

  close() {
    if (this.#handle) {
      this.#call(ops.close);
      this.#handles.unregister(this);
      this.#handle = 0;
    }
  }

  commit() { this.#call(ops.commit); }
  image() { return this.#call(ops.image, undefined, undefined, true); }
  stats() { return wide(this.#call(ops.stats), 'blocks', 'free', 'largestFree', 'files', 'links'); }

  lookup(parent, name) { return BigInt(this.#call(ops.lookup, entry(parent, name))); }
  getattr(ino) { return attrs(this.#call(ops.getattr, { ino: decimal(ino) })); }
  setattr(ino, { size, mode, atime, mtime }) {
    return attrs(this.#call(ops.setattr, {
      ino: decimal(ino), size: optional(size), mode, atime: optional(atime), mtime: optional(mtime),
    }));
  }
  mkdir(parent, name, mode = 0o755) {
    return BigInt(this.#call(ops.mkdir, { ...entry(parent, name), mode }));
  }
  create(parent, name, mode = 0o644) {
    return BigInt(this.#call(ops.create, { ...entry(parent, name), mode }));
  }
  read(ino, offset, len) {
    return this.#call(ops.read, { ino: decimal(ino), offset: decimal(offset), len }, undefined, true);
  }
  write(ino, offset, data) {
    return Number(this.#call(ops.write, { ino: decimal(ino), offset: decimal(offset) }, bytes(data)));
  }
  readdir(ino, cookie = 0n, limit = 256) {
    const page = this.#call(ops.readdir, { ino: decimal(ino), cookie: decimal(cookie), limit });
    return {
      entries: page.entries.map(value => wide(value, 'ino')),
      nextCookie: page.nextCookie === null ? null : BigInt(page.nextCookie),
    };
  }
  rename(parent, name, newParent, newName) {
    this.#call(ops.rename, { ...entry(parent, name), newParent: decimal(newParent), newName });
  }
  unlink(parent, name) { this.#call(ops.unlink, entry(parent, name)); }
  rmdir(parent, name) { this.#call(ops.rmdir, entry(parent, name)); }
}

class LinkStore {
  #call;
  constructor(call) { this.#call = call; }
  create(source, target) {
    return BigInt(this.#call(ops.linkCreate, { source: decimal(source), target: decimal(target) }));
  }
  update(index, source, target) {
    this.#call(ops.linkUpdate, { index: decimal(index), source: decimal(source), target: decimal(target) });
  }
  delete(index) { this.#call(ops.linkDelete, { index: decimal(index) }); }
  get(index) { return link(this.#call(ops.linkGet, { index: decimal(index) })); }
  count(query) { return BigInt(this.#call(ops.linkCount, pattern(query))); }
  *each(query) {
    const match = pattern(query);
    let after = '0';
    do {
      const page = this.#call(ops.linkPage, { ...match, after, limit: 256 });
      for (const value of page.entries) yield link(value);
      after = page.nextCookie;
    } while (after !== null);
  }
}
