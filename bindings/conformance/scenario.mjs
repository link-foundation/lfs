export function equal(actual, expected) {
  if (actual !== expected) throw new Error(`expected ${expected}, received ${actual}`);
}

function sequence(actual, expected) {
  equal(actual.length, expected.length);
  expected.forEach((value, i) => equal(actual[i], value));
}

export function rejects(status, action) {
  try {
    action();
  } catch (error) {
    equal(error.status, status);
    if (!error.message) throw new Error('LinksFs error had no message');
    return;
  }
  throw new Error(`expected LinksFs status ${status}`);
}

export function write(volume, f, ROOT_INO, Status) {
  equal(volume.stats().blockSize, f.blockSize);
  const dir = volume.mkdir(ROOT_INO, f.dir);
  volume.mkdir(ROOT_INO, f.extra);
  volume.rmdir(ROOT_INO, f.extra);
  const ino = volume.create(dir, f.file);
  rejects(Status.Exists, () => volume.create(dir, f.file));
  equal(volume.write(ino, f.offset, Uint8Array.from(f.payload)), f.payload.length);
  volume.setattr(ino, { mode: f.fileMode, atime: BigInt(f.atime), mtime: BigInt(f.mtime) });
  volume.rename(dir, f.file, dir, f.renamed);
  const extra = volume.create(dir, f.extra);
  rejects(Status.NotEmpty, () => volume.rmdir(ROOT_INO, f.dir));
  const first = volume.readdir(dir, 0n, 1);
  const second = volume.readdir(dir, first.nextCookie, 1);
  equal(second.nextCookie, null);
  sequence([first.entries[0].ino, second.entries[0].ino].sort(), [ino, extra].sort());
  volume.setattr(extra, { size: 9n });
  equal(volume.getattr(extra).size, 9n);
  volume.unlink(dir, f.extra);
  const endpoint = BigInt(f.endpoint);
  const temp = BigInt(f.temporaryEndpoint);
  const link = volume.links.create(0n, temp);
  volume.links.update(link, 0n, endpoint);
  equal(volume.links.get(link).target, endpoint);
  rejects(Status.Exists, () => volume.links.create(0n, endpoint));
  const deleted = volume.links.create(temp, endpoint);
  volume.links.delete(deleted);
  rejects(Status.NotFound, () => volume.links.get(deleted));
  volume.commit();
}

export function read(volume, f, ROOT_INO, Status) {
  const dir = volume.lookup(ROOT_INO, f.dir);
  equal(volume.getattr(dir).kind, 'directory');
  const ino = volume.lookup(dir, f.renamed);
  const attr = volume.getattr(ino);
  equal(attr.kind, 'file');
  equal(attr.mode, f.fileMode);
  equal(attr.atime, BigInt(f.atime));
  equal(attr.mtime, BigInt(f.mtime));
  equal(attr.size, BigInt(f.offset + f.payload.length));
  sequence(volume.read(ino, 0, 1024), [...Array(f.offset).fill(0), ...f.payload]);
  equal(volume.read(ino, 900, 12).length, 0);
  sequence(volume.readdir(dir, 0n, 1).entries.map(entry => entry.name), [f.renamed]);
  rejects(Status.NotFound, () => volume.lookup(dir, f.extra));
  rejects(Status.NotFound, () => volume.lookup(dir, f.file));
  rejects(Status.ReadOnly, () => volume.write(ino, 0, Uint8Array.of(0)));
  const endpoint = BigInt(f.endpoint);
  equal(volume.links.count({ target: endpoint }), BigInt([...volume.links.each({ target: endpoint })].length));
  equal(volume.links.count({ source: 0n, target: endpoint }), 1n);
  const [link] = Array.from(volume.links.each({ source: 0n, target: endpoint }));
  equal(link.source, 0n);
  equal(link.target, endpoint);
  equal(volume.links.count({ index: link.index, target: 0n }), 0n);
  equal(Array.from(volume.links.each({ index: link.index }))[0].index, link.index);
}
