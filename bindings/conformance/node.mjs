import { readFileSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { equal, read, rejects, write } from './scenario.mjs';

const f = JSON.parse(readFileSync(new URL('./fixture.json', import.meta.url)));
const options = { blockSize: f.blockSize, layout: f.layout, nameEncoding: f.nameEncoding };
const overrides = { 'protect-structure': 'true' };
const [mode, path, memoryPath] = process.argv.slice(2);
const consumer = process.env.LINKS_FS_NPM_CONSUMER;
const binding = consumer
  ? pathToFileURL(createRequire(resolve(consumer, 'package.json')).resolve('links-fs'))
  : new URL('../js/node.mjs', import.meta.url);
const { ROOT_INO, Status, load } = await import(binding);
const lfs = await load();
if (mode === 'write') {
  const v = lfs.format({ path, size: f.size }, options, f.label);
  rejects(Status.InUse, () => lfs.open(path, true));
  rejects(Status.InUse, () => lfs.format({ path, size: f.size }));
  write(v, f, ROOT_INO, Status);
  v.close();

  const memory = lfs.format(f.size, options, f.label);
  write(memory, f, ROOT_INO, Status);
  const image = memory.image();
  writeFileSync(memoryPath, image);
  rejects(Status.CorruptVolume, () => lfs.open(image.subarray(0, 1024)));
  memory.close();

  const small = lfs.format(256 * 1024);
  const inode = small.create(ROOT_INO, 'full');
  rejects(Status.NoSpace, () => small.write(inode, f.size, Uint8Array.of(1)));
  small.close();

  const iterator = lfs.format(f.size, options);
  for (let i = 0n; i < 270n; i++) iterator.links.create(0n, (1n << 63n) + i);
  const rows = [...iterator.links.each({ source: 0n })];
  equal(rows.length, 270);
  equal(new Set(rows.map(row => row.index)).size, rows.length);
  equal(iterator.links.count({ source: 0n }), BigInt(rows.length));
  iterator.close();

  rejects(Status.CorruptVolume, () => lfs.open(Uint8Array.of(0)));
  rejects(Status.InvalidArgument, () => lfs.format(1, options));
  rejects(Status.InvalidArgument, () => lfs.format({ path, size: 1 }, options));
} else if (mode === 'read') {
  const file = lfs.open(path, false, overrides);
  const reader = lfs.open(path);
  rejects(Status.InUse, () => lfs.open(path, true));
  read(file, f, ROOT_INO, Status);
  reader.close();
  file.close();
  const memory = lfs.open(readFileSync(path));
  read(memory, f, ROOT_INO, Status);
  memory.close();
} else {
  throw new Error('expected write or read');
}
