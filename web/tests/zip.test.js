import test from "node:test";
import assert from "node:assert/strict";
import { deflateRawSync } from "node:zlib";
import { readCartridge, unzip } from "../js/zip.js";

// "123456789" has the standard CRC-32 check value.
function entry(name, { deflate = false, descriptor = false } = {}) {
  const bytes = Buffer.from("123456789");
  const file = Buffer.from(name);
  const data = deflate ? deflateRawSync(bytes) : bytes;
  const sizes = Buffer.alloc(12);
  sizes.writeUInt32LE(0xcbf43926);
  sizes.writeUInt32LE(data.length, 4);
  sizes.writeUInt32LE(bytes.length, 8);
  const header = Buffer.alloc(30);
  header.writeUInt32LE(0x04034b50);
  header.writeUInt16LE(deflate ? 8 : 0, 8);
  header.writeUInt16LE(file.length, 26);
  if (!descriptor) {
    sizes.copy(header, 14);
    return Buffer.concat([header, file, data]);
  }
  header.writeUInt16LE(8, 6);
  const local = Buffer.concat([header, file, data, Buffer.from("504b0708", "hex"), sizes]);
  const directory = Buffer.alloc(46);
  directory.writeUInt32LE(0x02014b50);
  header.copy(directory, 8, 6, 10);
  sizes.copy(directory, 16);
  directory.writeUInt16LE(file.length, 28);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50);
  end.writeUInt16LE(1, 8);
  end.writeUInt16LE(1, 10);
  end.writeUInt32LE(directory.length + file.length, 12);
  end.writeUInt32LE(local.length, 16);
  return Buffer.concat([local, directory, file, end]);
}

test("stored game skips Mac metadata and directories", async () => {
  const zip = Buffer.concat([entry("__MACOSX/test.nes"), entry("._test.nes"), entry("a/b/游戏.NES")]);
  const rom = await unzip(zip);
  assert.equal(rom.name, "游戏.NES");
  assert.equal(Buffer.from(rom.data).toString(), "123456789");
});

test("deflated disk with a descriptor uses the central directory", async () => {
  const rom = await unzip(entry("a\\test.fds", { deflate: true, descriptor: true }));
  assert.equal(rom.name, "test.fds");
  assert.equal(Buffer.from(rom.data).toString(), "123456789");
});

test("empty, ambiguous, corrupt and truncated archives are rejected", async () => {
  await assert.rejects(unzip(entry("readme.txt")), /No .nes/);
  const zip = entry("test.nes");
  await assert.rejects(unzip(Buffer.concat([zip, entry("test.fds")])), /exactly one/);
  await assert.rejects(unzip(zip.subarray(0, -1)), /Incomplete/);
  zip[zip.length - 1] ^= 1;
  await assert.rejects(unzip(zip), /checksum/);
  zip.writeUInt32LE(64 * 1024 * 1024 + 16 + 512 + 1, 22);
  await assert.rejects(unzip(zip), /64 MiB/);
});

test("the largest cartridge fits, with its header", async () => {
  const data = new Uint8Array(16 + 64 * 1024 * 1024);
  data.set([0x4e, 0x45, 0x53, 0x1a, 26 << 2, 0, 0xc0, 8, 1, 15, 0, 12]);
  const result = await readCartridge({ name: "YH2018A.nes", size: data.length, arrayBuffer: async () => data.buffer });
  assert.equal(result.data.length, data.length);
});
