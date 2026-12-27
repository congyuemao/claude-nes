const decode = new TextDecoder();
// What the core takes, with a header and a trainer around it.
const maxRom = 64 * 1024 * 1024 + 16 + 512;

// Most ZIPs store sizes in the local header. Streaming writers put sizes in
// the central directory and follow each payload with an optional signed descriptor.
function directorySizes(v) {
  const u16 = p => v.getUint16(p, true);
  const u32 = p => v.getUint32(p, true);
  const sizes = new Map();
  for (let end = v.byteLength - 22; end >= Math.max(0, v.byteLength - 65557); end--) {
    if (u32(end) !== 0x06054b50 || end + 22 + u16(end + 20) !== v.byteLength) continue;
    let at = u32(end + 16);
    for (let i = 0; i < u16(end + 10); i++) {
      if (at + 46 > end || u32(at) !== 0x02014b50) throw Error("Invalid ZIP directory (目录损坏)");
      sizes.set(u32(at + 42), [u32(at + 20), u32(at + 24), u32(at + 16)]);
      at += 46 + u16(at + 28) + u16(at + 30) + u16(at + 32);
    }
    return sizes;
  }
  throw Error("Missing ZIP directory (缺少目录)");
}
const crcTable = Uint32Array.from({ length: 256 }, (_, n) => {
  for (let i = 0; i < 8; i++) n = (n >>> 1) ^ (n & 1 ? 0xedb88320 : 0);
  return n;
});
export async function unzip(bytes) {
  const v = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const u16 = p => v.getUint16(p, true);
  const u32 = p => v.getUint32(p, true);
  let at = 0, sizes, rom;
  while (at + 4 <= bytes.length && u32(at) === 0x04034b50) {
    if (at + 30 > bytes.length) throw Error("Incomplete ZIP header (文件头不完整)");
    const flags = u16(at + 6), method = u16(at + 8), nameLen = u16(at + 26);
    const start = at + 30 + nameLen + u16(at + 28);
    let packed = u32(at + 18), length = u32(at + 22), crc = u32(at + 14);
    if (flags & 8) {
      sizes ??= directorySizes(v);
      if (!sizes.has(at)) throw Error("Invalid ZIP entry (条目损坏)");
      [packed, length, crc] = sizes.get(at);
    }
    const end = start + packed;
    if (end > bytes.length) throw Error("Incomplete ZIP payload (文件不完整)");
    const name = decode.decode(bytes.subarray(at + 30, at + 30 + nameLen));
    if (/\.(nes|fds)$/i.test(name) && !/(^|\/)__MACOSX\/|(^|\/)\._/.test(name)) {
      if (rom) throw Error("Choose a ZIP with exactly one game file (仅限单个游戏)");
      if (flags & 1) throw Error("Encrypted ZIP (加密压缩包)");
      if (method !== 0 && method !== 8) throw Error("ZIP must use Store or Deflate (压缩格式不支持)");
      if (length > maxRom) throw Error("ROM exceeds 64 MiB (卡带过大)");
      rom = { name: name.split(/[\\/]/).pop(), data: bytes.subarray(start, end), length, crc, method };
    }
    at = end;
    if (flags & 8) at += (end + 4 <= bytes.length && u32(end) === 0x08074b50) ? 16 : 12;
    if (at > bytes.length) throw Error("Truncated ZIP descriptor (文件不完整)");
  }
  if (!rom) throw Error("No .nes or .fds file in this ZIP (未找到游戏)");
  let data = rom.data;
  if (rom.method === 8) {
    const reader = new Blob([data]).stream().pipeThrough(new DecompressionStream("deflate-raw")).getReader();
    data = new Uint8Array(rom.length);
    let pos = 0;
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      if (pos + value.length > data.length) {
        await reader.cancel();
        throw Error("Incorrect ZIP length (长度不符)");
      }
      data.set(value, pos);
      pos += value.length;
    }
    if (pos !== data.length) throw Error("Incomplete ZIP member (文件不完整)");
  }
  let crc = -1;
  for (const byte of data) crc = crcTable[(crc ^ byte) & 255] ^ (crc >>> 8);
  if (data.length !== rom.length || (~crc >>> 0) !== rom.crc) throw Error("ZIP checksum mismatch (校验失败)");
  return { name: rom.name, data };
}
export async function readCartridge(file) {
  const zipped = /\.zip$/i.test(file.name);
  if (!zipped && !/\.(nes|fds)$/i.test(file.name)) throw Error("Choose a .nes, .fds or .zip file (请选择游戏文件)");
  if (file.size > (zipped ? 2 * maxRom : maxRom)) throw Error("File too large (文件过大)");
  const bytes = new Uint8Array(await file.arrayBuffer());
  return zipped ? unzip(bytes) : { name: file.name, data: bytes };
}
