# LinksFs ABI v1

The symbols in [links_fs.h](links_fs.h) are exported from the native cdylib and
from the `wasm32-unknown-unknown` cdylib, both built with the Cargo feature
`bindings`. The latter also exports `lfs_v1_set_time(int64_t ns)` and
`memory`. Set the clock before operations that create or change timestamps.

`lfs_v1_call` takes an operation number, a volume handle, a UTF-8 JSON request
and an optional byte input. Pass handle zero for format and open. A span of
length zero can have a null pointer. In native code the input can be any
readable span. In Wasm copy input to linear memory allocated with
`lfs_v1_alloc` and free it with the original pointer and length.

A call returns the status from the header and writes either its result or the
UTF-8 error message to the calling thread's output buffer. Read the buffer
before calling another operation or clearing it. The buffer belongs to the
library. Call `lfs_v1_clear_output` after copying or decoding it. A result with
length zero has no payload unless the operation returns binary data, in which
case it represents an empty byte sequence. Native handles can be used from
other threads. Calls with the same handle are serialized inside the library.

## Requests and responses

The fields in brackets are optional and accept either absence or JSON
`null`, except `label`, `writable`, and `overrides`, which default when
omitted. A path is a UTF-8 host path. `writable` is a boolean and `overrides`
is an object of LFS configuration key/value strings. Modes are permission
bits, encoded as integers without a file type. Modes, handle IDs, `blockSize`,
`uid`, `gid`, `len` and `limit` are JSON numbers. All other integers use
decimal JSON strings. Timestamps are signed nanoseconds since the Unix epoch.

| Operation | Request fields | Result |
| --- | --- | --- |
| `FORMAT` | `size`, [`path`, `label`, `blockSize`, `layout`, `nameEncoding`, `journalBlocks`, `uid`, `gid`] | Volume handle |
| `OPEN` | [`path`, `writable`, `overrides`] | Volume handle |
| `CLOSE` | None | Empty. Commits writable volumes and invalidates the handle on success. |
| `COMMIT` | None | Empty |
| `STATS` | None | `blockSize`, `blocks`, `free`, `largestFree`, `files`, `links` |
| `IMAGE` | None | Raw bytes of the current memory device |
| `LOOKUP` | `parent`, `name` | Inode |
| `GETATTR` | `ino` | `ino`, `kind`, `size`, `mode`, `atime`, `mtime`, `ctime` |
| `SETATTR` | `ino`, [`size`, `mode`, `atime`, `mtime`] | Updated attributes |
| `MKDIR` or `CREATE` | `parent`, `name`, `mode` | New inode |
| `READ` | `ino`, `offset`, `len` | Raw bytes |
| `WRITE` | `ino`, `offset`, with raw bytes in the separate data span | Bytes written |
| `READDIR` | `ino`, `cookie`, `limit` | `entries` with `ino`, `name`, `kind`, plus `nextCookie` |
| `RENAME` | `parent`, `name`, `newParent`, `newName` | Empty |
| `UNLINK` or `RMDIR` | `parent`, `name` | Empty |
| `LINK_CREATE` | `source`, `target` | New link index |
| `LINK_UPDATE` | `index`, `source`, `target` | Empty |
| `LINK_DELETE` | `index` | Empty |
| `LINK_GET` | `index` | `index`, `source`, `target` |
| `LINK_COUNT` | [`index`, `source`, `target`] | Number of matching links |
| `ABANDON` | None | Empty. Releases the handle without an implicit commit. |
| `LINK_PAGE` | `after`, `limit`, [`index`, `source`, `target`] | `entries` with `index`, `source`, `target`, plus `nextCookie` |

For a memory device, omit `path`. In `OPEN`, put the memory image in the
separate data span and use `writable: true` to change the copy. Call `COMMIT`
before `IMAGE` to include pending changes. Host-file opens use an empty data
span.

The initial directory cookie and link cursor are both `"0"`. Pass
`nextCookie` from the last page as `cookie` or `after`, respectively. A null
cookie indicates the final page. Limits range from 1 through 4096. Keep the
directory or store unchanged while using its cursor. Link pages are in
ascending index order. Absent and null query fields are wildcards. The value
`"0"` matches a literal null endpoint. Links use the raw 64-bit LFS encoding
with the high bit set for external endpoints. Entry kinds are `file`,
`directory`, and `symlink`.

The Wasm module imports the `lfs_host` device callbacks declared in
`src/bindings/device.rs`. The browser wrapper
supplies stubs for host-file operations. The Node wrapper forwards file I/O to
the matching native library so the Wasm device participates in LFS's file locks.
