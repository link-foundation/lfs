import { readFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import { instantiate, Status } from './index.mjs';

export { ROOT_INO, Status, LinksFsError } from './index.mjs';

const require = createRequire(import.meta.url);
const utf8 = new TextEncoder();
const nativeFiles = {
  linux: ['linux', 'liblinks_fs.so'],
  darwin: ['osx', 'liblinks_fs.dylib'],
  win32: ['win', 'links_fs.dll'],
};

function loadDevice() {
  const koffi = require('koffi');
  const [os, file] = nativeFiles[process.platform] ?? [];
  if (!os) throw new Error(`unsupported Node platform ${process.platform}`);
  const native = koffi.load(process.env.LINKS_FS_NATIVE ??
    fileURLToPath(new URL(`./runtimes/${os}-${process.arch}/native/${file}`, import.meta.url)));
  const method = (name, args, result = 'uint32_t') => native.func(`${result} lfs_v1_${name}(${args})`);
  if (method('version', '')() !== 1) throw new Error('unsupported native LinksFs ABI');
  return {
    open: method('device_open', 'void *, size_t, uint32_t, uint64_t, void *'),
    read: method('device_read', 'uint32_t, uint64_t, void *, size_t'),
    write: method('device_write', 'uint32_t, uint64_t, void *, size_t'),
    sync: method('device_sync', 'uint32_t'),
    close: method('device_close', 'uint32_t'),
    ptr: method('output_ptr', '', 'void *'),
    len: method('output_len', '', 'size_t'),
    clear: method('clear_output', '', 'void'),
    view: koffi.view,
  };
}

function fileHost(memory) {
  let native;
  let error;
  const buffer = (ptr, len) => Buffer.from(memory().buffer, ptr >>> 0, len >>> 0);
  function invoke(run) {
    error = undefined;
    try {
      native ??= loadDevice();
    } catch (cause) {
      error = utf8.encode(`host file device unavailable: ${cause.message}`);
      return Status.Unsupported;
    }
    try {
      const status = run(native);
      if (status !== Status.Ok) {
        const len = Number(native.len());
        // The native output is owned by Rust. Copy it before clearing it.
        error = Uint8Array.from(new Uint8Array(native.view(native.ptr(), len)));
      }
      return status;
    } catch (cause) {
      error = utf8.encode(cause.message);
      return Status.Io;
    } finally {
      native.clear();
    }
  }
  return {
    device_open(path, len, mode, size, out) {
      return invoke(api => api.open(buffer(path, len), len >>> 0, mode,
        BigInt.asUintN(64, size), buffer(out, 16)));
    },
    device_read(handle, offset, data, len) {
      return invoke(api => api.read(handle >>> 0, BigInt.asUintN(64, offset), buffer(data, len), len >>> 0));
    },
    device_write(handle, offset, data, len) {
      return invoke(api => api.write(handle >>> 0, BigInt.asUintN(64, offset), buffer(data, len), len >>> 0));
    },
    device_sync: handle => invoke(api => api.sync(handle >>> 0)),
    device_close: handle => invoke(api => api.close(handle >>> 0)),
    device_error(out, capacity) {
      const message = error?.subarray(0, capacity >>> 0);
      if (message) buffer(out, message.length).set(message);
      return message?.length ?? 0;
    },
  };
}

export async function load(source = new URL('./links_fs.wasm', import.meta.url)) {
  const input = source instanceof URL && source.protocol === 'file:' ? await readFile(source) : source;
  return instantiate(input, fileHost);
}
