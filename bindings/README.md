# LinksFs language bindings

`LinksFs` on NuGet and `links-fs` on npm use the Rust crate's version and read
the same LFS image format as the `lfs` CLI.

## .NET

The managed library targets .NET 8 and includes native runtimes for
`linux-x64`, `linux-arm64`, `osx-x64`, `osx-arm64`, and `win-x64`. The Linux
runtimes use glibc.

```sh
dotnet add package LinksFs
```

```csharp
using LinksFs;

using (var volume = Volume.Format("volume.img", 2 * 1024 * 1024, label: "example"))
{
    ulong dir = volume.Mkdir(Volume.RootIno, "objects");
    ulong ino = volume.Create(dir, "hello");
    volume.Write(ino, 0, "hello"u8);
    volume.Commit();
}

using var reopened = Volume.Open("volume.img");
ulong objects = reopened.Lookup(Volume.RootIno, "objects");
byte[] bytes = reopened.Read(reopened.Lookup(objects, "hello"), 0, 5);
```

To use memory, omit the path from `Volume.Format`, commit and call
`volume.Image()`. Pass its bytes to `Volume.Open` to reopen a copy.
`LinksFsException.Status` contains the stable error code.

## JavaScript

```sh
npm install links-fs
```

```js
import { load, ROOT_INO } from 'links-fs';

const fs = await load();
const volume = fs.format(2 * 1024 * 1024, {}, 'example');
const dir = volume.mkdir(ROOT_INO, 'objects');
const ino = volume.create(dir, 'hello');
volume.write(ino, 0, new TextEncoder().encode('hello'));
volume.commit();
const image = volume.image();
volume.close();

const reopened = fs.open(image);
const bytes = reopened.read(ino, 0, 5);
reopened.close();
```

In Node, pass `{path, size}` to `format` or pass a path string to `open` to
use a host file. The Node wrapper uses the platform's bundled native library
and `koffi` for file I/O and locking. Memory volumes run entirely in Wasm.
When serving directly to browsers, serve the package's `index.mjs` and
`links_fs.wasm` together. You can also pass a Wasm URL, byte array, or
`WebAssembly.Module` to `load`. Browser volumes use memory images.

JavaScript returns 64-bit fields as `bigint` and accepts `bigint` or safe integer
inputs for those fields. Bytes use `Uint8Array`. `LinksFsError.status` contains
the stable error code.

## API behavior

- Writable host files use an exclusive OS lock shared with the Rust CLI.
  Readers take shared locks. Opens that conflict return `InUse`.
- `open` defaults to read-only. It accepts a writable flag and a dictionary
  of LFS runtime overrides such as `{ 'protect-structure': 'true' }`.
- `getattr` returns the file type, size, mode, and inode timestamps.
  `setattr` accepts optional size, mode, access time, and modification time.
  The change time is updated by LFS. Times are nanoseconds since the Unix epoch.
- `readdir` starts with cookie 0. Continue with the returned cookie until it is
  null. Keep the directory unchanged while paging.
- Use `volume.links` in JavaScript and `volume.Links` in C# to create, update,
  delete, and read doublets. `count` and `each` match optional index, source, and
  target fields. Null or omitted fields match any value. Zero matches a literal
  null endpoint. The returned links are ordered by index. The store includes
  the filesystem's own links, which the default `protect-structure` setting
  guards from application writes.
- Close a volume to commit pending changes and release its device. To obtain a
  memory snapshot, commit first and copy the image before closing.

The C header and wire contract are in the [ABI reference](abi.md).

## Release and conformance

The Language Bindings workflow builds the five native runtimes and the Wasm
module, packs both packages with the version in `Cargo.toml`, and tests them as
installed packages. The shared fixture exercises files, attribute updates,
directory pagination, and doublets. Every language reopens the host-file and
memory images produced by each writer. The CLI runs `lfs fsck` on all six images.

The crate release calls the workflow using its release tag. The publish job
uses the repository secrets `NPM_TOKEN` and `NUGET_API_KEY` for the registry
uploads. The build jobs keep the packages as workflow artifacts.
