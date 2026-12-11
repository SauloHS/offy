(() => {
  const STARTERS = [
    "offy-pocket-atlas-01-window-seat.mus",
    "offy-pocket-atlas-02-switchyard.mus",
    "offy-pocket-atlas-03-lantern-ferry.mus",
  ];
  const SILENT =
    "data:audio/wav;base64,UklGRiQAAABXQVZFZm10IBAAAAABAAEAESsAACJWAAACABAAZGF0YQAAAAA=";
  const encoder = new TextEncoder();
  const decoder = new TextDecoder();

  const openDb = () =>
    new Promise((resolve, reject) => {
      const request = indexedDB.open("offy-web", 1);
      request.onupgradeneeded = () => {
        for (const name of ["tracks", "audio", "playlists", "kv"]) {
          request.result.createObjectStore(name);
        }
      };
      request.onsuccess = () => resolve(request.result);
      request.onerror = () => reject(request.error);
    });
  let dbPromise;
  const db = () => (dbPromise ||= openDb());

  const run = async (store, mode, work) => {
    const database = await db();
    return new Promise((resolve, reject) => {
      const transaction = database.transaction(store, mode);
      const request = work(transaction.objectStore(store));
      transaction.oncomplete = () => resolve(request ? request.result : undefined);
      transaction.onerror = () => reject(transaction.error);
      transaction.onabort = () => reject(transaction.error);
    });
  };
  const get = (store, key) => run(store, "readonly", (s) => s.get(key));
  const put = (store, key, value) => run(store, "readwrite", (s) => s.put(value, key));
  const remove = (store, key) => run(store, "readwrite", (s) => s.delete(key));
  const entries = async (store) => {
    const database = await db();
    return new Promise((resolve, reject) => {
      const transaction = database.transaction(store, "readonly");
      const objects = transaction.objectStore(store);
      const keys = objects.getAllKeys();
      const values = objects.getAll();
      transaction.oncomplete = () =>
        resolve(keys.result.map((key, index) => [key, values.result[index]]));
      transaction.onerror = () => reject(transaction.error);
    });
  };
  const kvGet = async (key, fallback) => (await get("kv", key)) ?? fallback;
  const kvSet = (key, value) => put("kv", key, value);

  const toB64 = (bytes) => {
    let text = "";
    for (let i = 0; i < bytes.length; i += 0x8000) {
      text += String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000));
    }
    return btoa(text);
  };
  const fromB64 = (text) =>
    text ? Uint8Array.from(atob(text), (c) => c.charCodeAt(0)) : new Uint8Array();

  const parseMus = (buffer) => {
    const bytes = new Uint8Array(buffer);
    const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    const magic = [79, 77, 85, 83, 1];
    if (bytes.length < 21 || magic.some((value, i) => bytes[i] !== value)) {
      throw new Error("unsupported .mus version");
    }
    const lengths = [0, 1, 2, 3].map((i) => view.getUint32(5 + i * 4, true));
    let offset = 21;
    const part = (length) => {
      if (offset + length > bytes.length) throw new Error("invalid .mus payload length");
      const slice = bytes.subarray(offset, offset + length);
      offset += length;
      return slice;
    };
    const meta = JSON.parse(decoder.decode(part(lengths[0])));
    return { meta, cover: part(lengths[1]), audio: part(lengths[2]), extra: part(lengths[3]) };
  };

  const encodeMus = ({ meta, cover, audio }) => {
    const metaBytes = encoder.encode(JSON.stringify(meta));
    const parts = [metaBytes, cover, audio, new Uint8Array()];
    const header = new DataView(new ArrayBuffer(21));
    [79, 77, 85, 83, 1].forEach((value, i) => header.setUint8(i, value));
    parts.forEach((part, i) => header.setUint32(5 + i * 4, part.length, true));
    return new Blob([header.buffer, ...parts]);
  };

  const safeName = (name) => {
    const clean = [...name]
      .map((c) => (c.charCodeAt(0) < 32 || '<>:"/\\|?*\'&'.includes(c) ? "_" : c))
      .slice(0, 80)
      .join("")
      .trim()
      .replace(/^\.+|\.+$/g, "");
    return clean || "track";
  };
  const freeName = (taken, stem, extension) => {
    const base = safeName(stem);
    let name = `${base}.${extension}`;
    for (let n = 2; taken.has(name); n++) name = `${base} (${n}).${extension}`;
    return name;
  };

  const toTrack = (record) => ({
    path: record.path,
    title: record.meta.title,
    artist: record.meta.artist,
    album: record.meta.album,
    duration_secs: record.meta.duration_secs,
    cover_b64: record.cover_b64,
  });
  const allRecords = async () => (await entries("tracks")).map(([, record]) => record);
  const saveMus = async (name, mus) => {
    const record = { path: name, meta: mus.meta, cover_b64: toB64(mus.cover) };
    await put("audio", name, new Blob([mus.audio], { type: "audio/mpeg" }));
    await put("tracks", name, record);
    return record;
  };
  const trackNames = async () => new Set((await entries("tracks")).map(([key]) => key));

  const syncsafe = (b, o) => (b[o] << 21) | (b[o + 1] << 14) | (b[o + 2] << 7) | b[o + 3];
  const decodeText = (bytes) => {
    if (!bytes.length) return "";
    const kind = bytes[0];
    let body = bytes.subarray(1);
    let label = "latin1";
    if (kind === 3) label = "utf-8";
    if (kind === 1 || kind === 2) {
      label = kind === 2 ? "utf-16be" : "utf-16le";
      if (body[0] === 0xff && body[1] === 0xfe) body = body.subarray(2);
      else if (body[0] === 0xfe && body[1] === 0xff) {
        label = "utf-16be";
        body = body.subarray(2);
      }
    }
    return new TextDecoder(label).decode(body).replace(/\0+$/, "").trim();
  };
  const readPicture = (frame) => {
    const kind = frame[0];
    let i = 1;
    while (i < frame.length && frame[i] !== 0) i++;
    i += 2;
    if (kind === 1 || kind === 2) {
      while (i + 1 < frame.length && !(frame[i] === 0 && frame[i + 1] === 0)) i += 2;
      i += 2;
    } else {
      while (i < frame.length && frame[i] !== 0) i++;
      i += 1;
    }
    return frame.subarray(i);
  };
  const readId3 = (bytes) => {
    const found = {};
    if (bytes.length < 10 || decoder.decode(bytes.subarray(0, 3)) !== "ID3") return found;
    const version = bytes[3];
    const end = Math.min(bytes.length, 10 + syncsafe(bytes, 6));
    const idLength = version === 2 ? 3 : 4;
    const headLength = version === 2 ? 6 : 10;
    let offset = 10;
    if (version >= 3 && bytes[5] & 0x40) {
      offset += version === 4 ? syncsafe(bytes, 10) : new DataView(bytes.buffer, bytes.byteOffset).getUint32(10) + 4;
    }
    while (offset + headLength <= end && bytes[offset] !== 0) {
      const id = decoder.decode(bytes.subarray(offset, offset + idLength));
      let size;
      if (version === 2) size = (bytes[offset + 3] << 16) | (bytes[offset + 4] << 8) | bytes[offset + 5];
      else if (version === 4) size = syncsafe(bytes, offset + 4);
      else size = new DataView(bytes.buffer, bytes.byteOffset).getUint32(offset + 4);
      const frame = bytes.subarray(offset + headLength, offset + headLength + size);
      if (id === "TIT2" || id === "TT2") found.title = decodeText(frame);
      if (id === "TPE1" || id === "TP1") found.artist = decodeText(frame);
      if (id === "TALB" || id === "TAL") found.album = decodeText(frame);
      if ((id === "APIC" || id === "PIC") && !found.cover) found.cover = readPicture(frame);
      offset += headLength + size;
    }
    return found;
  };
  const durationOf = (file) =>
    new Promise((resolve) => {
      const probe = new Audio();
      const url = URL.createObjectURL(file);
      const finish = (value) => {
        URL.revokeObjectURL(url);
        resolve(value);
      };
      probe.preload = "metadata";
      probe.onloadedmetadata = () => finish(Math.floor(probe.duration) || 0);
      probe.onerror = () => finish(0);
      probe.src = url;
    });

  const files = new Map();
  let fileSeq = 0;
  const fileOf = (path) => {
    const file = files.get(path);
    if (!file) throw new Error("That file is no longer available. Choose it again.");
    return file;
  };
  const pick = (options) =>
    new Promise((resolve) => {
      const input = document.createElement("input");
      input.type = "file";
      input.multiple = !!options.multiple;
      const extensions = (options.filters || []).flatMap((f) => f.extensions).map((e) => "." + e);
      if (extensions.length) input.accept = extensions.join(",");
      input.style.display = "none";
      document.body.appendChild(input);
      const finish = (value) => {
        input.remove();
        resolve(value);
      };
      input.addEventListener("change", () => {
        const paths = [...input.files].map((file) => {
          const path = `web-file:${++fileSeq}:${file.name}`;
          files.set(path, file);
          return path;
        });
        finish(paths.length ? (options.multiple ? paths : paths[0]) : null);
      });
      input.addEventListener("cancel", () => finish(null));
      input.click();
    });

  const probeFile = async (file) => {
    const bytes = new Uint8Array(await file.slice(0, 4 * 1024 * 1024).arrayBuffer());
    const tags = readId3(bytes);
    const stem = file.name.replace(/\.[^.]+$/, "");
    return {
      title: tags.title || stem,
      artist: tags.artist || "Unknown Artist",
      album: tags.album || "Unknown Album",
      cover: tags.cover ? new Uint8Array(tags.cover) : new Uint8Array(),
      duration_secs: await durationOf(file),
    };
  };

  const timestamp = (value) => {
    const match = /^(\d{1,3}):(\d{1,2}(?:\.\d+)?)$/.exec(value);
    if (!match) return null;
    const seconds = Number(match[2]);
    if (!(seconds >= 0 && seconds < 60)) return null;
    return Math.round(Number(match[1]) * 60000 + seconds * 1000);
  };
  const parseLrc = (lrc, durationSecs) => {
    const lines = lrc.split(/\r?\n/).slice(0, 5000);
    const offsetLine = lines.map((l) => /^\s*\[offset:\s*(-?\d+)\s*\]/.exec(l)).find(Boolean);
    const offset = offsetLine ? Number(offsetLine[1]) : 0;
    const timed = [];
    for (const raw of lines) {
      let rest = raw.replace(/^﻿/, "").trim();
      const times = [];
      for (;;) {
        const match = /^\[([^\]]*)\]\s*/.exec(rest);
        if (!match) break;
        const time = timestamp(match[1]);
        if (time === null) break;
        times.push(time);
        rest = rest.slice(match[0].length);
      }
      for (const time of times.slice(0, 32)) timed.push([Math.max(0, time - offset), rest]);
    }
    timed.sort((a, b) => a[0] - b[0]);
    const end = Math.max(durationSecs * 1000, timed.length ? timed[timed.length - 1][0] + 5000 : 0);
    return timed
      .map(([start, text], i) => ({
        start_ms: start,
        end_ms: i + 1 < timed.length ? timed[i + 1][0] : end,
        text,
      }))
      .filter((cue) => cue.text);
  };

  const crcTable = (() => {
    const table = new Uint32Array(256);
    for (let n = 0; n < 256; n++) {
      let c = n;
      for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
      table[n] = c >>> 0;
    }
    return table;
  })();
  const crc32 = (bytes) => {
    let c = 0xffffffff;
    for (let i = 0; i < bytes.length; i++) c = crcTable[(c ^ bytes[i]) & 255] ^ (c >>> 8);
    return (c ^ 0xffffffff) >>> 0;
  };
  const zipStore = (items) => {
    const chunks = [];
    const central = [];
    let offset = 0;
    for (const [name, data] of items) {
      const label = encoder.encode(name);
      const crc = crc32(data);
      const local = new DataView(new ArrayBuffer(30));
      local.setUint32(0, 0x04034b50, true);
      local.setUint16(4, 20, true);
      local.setUint16(6, 0x0800, true);
      local.setUint16(12, 0x21, true);
      local.setUint32(14, crc, true);
      local.setUint32(18, data.length, true);
      local.setUint32(22, data.length, true);
      local.setUint16(26, label.length, true);
      chunks.push(new Uint8Array(local.buffer), label, data);
      const entry = new DataView(new ArrayBuffer(46));
      entry.setUint32(0, 0x02014b50, true);
      entry.setUint16(4, 20, true);
      entry.setUint16(6, 20, true);
      entry.setUint16(8, 0x0800, true);
      entry.setUint16(14, 0x21, true);
      entry.setUint32(16, crc, true);
      entry.setUint32(20, data.length, true);
      entry.setUint32(24, data.length, true);
      entry.setUint16(28, label.length, true);
      entry.setUint32(42, offset, true);
      central.push(new Uint8Array(entry.buffer), label);
      offset += 30 + label.length + data.length;
    }
    const size = central.reduce((sum, part) => sum + part.length, 0);
    const end = new DataView(new ArrayBuffer(22));
    end.setUint32(0, 0x06054b50, true);
    end.setUint16(8, items.length, true);
    end.setUint16(10, items.length, true);
    end.setUint32(12, size, true);
    end.setUint32(16, offset, true);
    return new Blob([...chunks, ...central, new Uint8Array(end.buffer)], { type: "application/zip" });
  };
  const readZip = (buffer) => {
    const bytes = new Uint8Array(buffer);
    const view = new DataView(buffer);
    let end = bytes.length - 22;
    while (end >= 0 && view.getUint32(end, true) !== 0x06054b50) end--;
    if (end < 0) throw new Error("This is not a valid zip file.");
    const count = view.getUint16(end + 10, true);
    let cursor = view.getUint32(end + 16, true);
    const items = [];
    for (let i = 0; i < count; i++) {
      if (view.getUint32(cursor, true) !== 0x02014b50) throw new Error("This zip file is damaged.");
      const method = view.getUint16(cursor + 10, true);
      const packed = view.getUint32(cursor + 20, true);
      const nameLength = view.getUint16(cursor + 28, true);
      const extraLength = view.getUint16(cursor + 30, true);
      const commentLength = view.getUint16(cursor + 32, true);
      const local = view.getUint32(cursor + 42, true);
      const name = decoder.decode(bytes.subarray(cursor + 46, cursor + 46 + nameLength));
      cursor += 46 + nameLength + extraLength + commentLength;
      const start = local + 30 + view.getUint16(local + 26, true) + view.getUint16(local + 28, true);
      const raw = bytes.subarray(start, start + packed);
      if (name.endsWith("/")) continue;
      items.push({
        name,
        read: async () => {
          if (method === 0) return raw;
          if (method !== 8) throw new Error("This zip uses an unsupported compression.");
          const stream = new Blob([raw]).stream().pipeThrough(new DecompressionStream("deflate-raw"));
          return new Uint8Array(await new Response(stream).arrayBuffer());
        },
      });
    }
    return items;
  };

  let callbackSeq = 0;
  const callbacks = new Map();
  const listeners = new Map();
  const emit = (event, payload) => {
    for (const { id, handler } of listeners.get(event) || []) {
      callbacks.get(handler)?.({ event, id, payload });
    }
  };

  const audio = new Audio();
  audio.preload = "auto";
  let current = null;
  let savedAt = 0;
  const status = () => ({
    playing: !!current && !audio.paused && !audio.ended,
    position_secs: audio.currentTime || 0,
    start_secs: 0,
    loaded: !!current,
    ended: !!current && audio.ended,
    local_path: current ? current.path : null,
  });
  const broadcast = () => {
    const state = status();
    emit("player-status", state);
    if (state.playing && state.local_path && Date.now() - savedAt > 3000) {
      savedAt = Date.now();
      kvSet("playback", { path: state.local_path, position_secs: state.position_secs, start_secs: 0 });
    }
  };
  for (const name of ["play", "pause", "ended", "seeked", "loadedmetadata", "timeupdate"]) {
    audio.addEventListener(name, broadcast);
  }

  const unlock = () => {
    audio.src = SILENT;
    audio.play().then(
      () => {
        if (audio.src === SILENT) audio.pause();
      },
      () => {}
    );
  };
  addEventListener("pointerdown", unlock, { once: true });
  addEventListener("keydown", unlock, { once: true });

  const setMediaSession = (record) => {
    if (!("mediaSession" in navigator)) return;
    navigator.mediaSession.metadata = new MediaMetadata({
      title: record.meta.title,
      artist: record.meta.artist,
      album: record.meta.album,
      artwork: record.cover_b64
        ? [{ src: "data:image/png;base64," + record.cover_b64, sizes: "512x512", type: "image/png" }]
        : [],
    });
  };
  for (const [action, payload] of [
    ["play", "play"],
    ["pause", "pause"],
    ["nexttrack", "next"],
    ["previoustrack", "previous"],
  ]) {
    try {
      navigator.mediaSession.setActionHandler(action, () => emit("media-control", payload));
    } catch (error) {
      void error;
    }
  }

  let objectUrl = null;
  const loadSource = async (source, next, resumeAt, play) => {
    audio.pause();
    if (objectUrl) URL.revokeObjectURL(objectUrl);
    objectUrl = source instanceof Blob ? URL.createObjectURL(source) : null;
    current = null;
    audio.src = objectUrl || source;
    await new Promise((resolve, reject) => {
      const clear = () => {
        audio.removeEventListener("loadedmetadata", good);
        audio.removeEventListener("error", bad);
      };
      const good = () => (clear(), resolve());
      const bad = () => (clear(), reject(new Error("This audio could not be loaded.")));
      audio.addEventListener("loadedmetadata", good);
      audio.addEventListener("error", bad);
    });
    current = next;
    if (resumeAt > 0) audio.currentTime = resumeAt;
    if (play) await audio.play();
    broadcast();
  };

  const readPlaylists = async () =>
    (await entries("playlists"))
      .map(([path, value]) => ({ ...value, path }))
      .sort((a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase()));
  const writePlaylist = ({ path, ...value }) => put("playlists", path, value);

  const jamendoKey = () => kvGet("settings", {}).then((s) => s.jamendo_client_id || "");
  const download = (blob, name) => {
    const url = URL.createObjectURL(blob);
    const link = document.createElement("a");
    link.href = url;
    link.download = name;
    document.body.appendChild(link);
    link.click();
    link.remove();
    setTimeout(() => URL.revokeObjectURL(url), 60000);
  };

  const cancelled = new Set();
  const defaults = { jamendo_client_id: "", captions_enabled: true, volume_balancing: false };

  const cmd = {
    async list_library() {
      return (await allRecords())
        .map(toTrack)
        .sort((a, b) => a.title.toLowerCase().localeCompare(b.title.toLowerCase()));
    },
    async read_prefill({ path }) {
      const info = await probeFile(fileOf(path));
      return { title: info.title, artist: info.artist, album: info.album, cover_b64: toB64(info.cover) };
    },
    async read_image_b64({ path }) {
      const file = fileOf(path);
      if (file.size > 10 * 1024 * 1024) throw new Error("Choose an image smaller than 10 MiB.");
      const bytes = new Uint8Array(await file.arrayBuffer());
      const png = bytes[0] === 0x89 && bytes[1] === 0x50;
      const jpeg = bytes[0] === 0xff && bytes[1] === 0xd8;
      if (!png && !jpeg) throw new Error("Choose a PNG or JPEG image.");
      return toB64(bytes);
    },
    async import_track({ mp3Path, title, artist, album, coverB64 }) {
      const file = fileOf(mp3Path);
      const info = await probeFile(file);
      const mus = {
        meta: {
          title: title ?? info.title,
          artist: artist ?? info.artist,
          album: album ?? info.album,
          duration_secs: info.duration_secs,
        },
        cover: coverB64 == null ? info.cover : fromB64(coverB64),
        audio: new Uint8Array(await file.arrayBuffer()),
      };
      const name = freeName(await trackNames(), mus.meta.title, "mus");
      navigator.storage?.persist?.();
      return toTrack(await saveMus(name, mus));
    },
    async edit_track({ path, title, artist, album, coverB64, lyricsText }) {
      const record = await get("tracks", path);
      if (!record) throw new Error("Invalid track path.");
      record.meta = { ...record.meta, title, artist, album };
      if (coverB64 != null) record.cover_b64 = coverB64;
      if (lyricsText != null) {
        if (!lyricsText.trim()) delete record.meta.lyrics;
        else {
          if (lyricsText.length > 512 * 1024 || !parseLrc(lyricsText, record.meta.duration_secs).length) {
            throw new Error("Choose a UTF-8 .lrc file with timed lines, such as [00:12.50]Hello.");
          }
          record.meta.lyrics = { lrc: lyricsText };
        }
      }
      await put("tracks", path, record);
      return toTrack(record);
    },
    async delete_track({ path }) {
      await remove("tracks", path);
      await remove("audio", path);
      for (const playlist of await readPlaylists()) {
        if (playlist.tracks.includes(path)) {
          await writePlaylist({ ...playlist, tracks: playlist.tracks.filter((t) => t !== path) });
        }
      }
    },
    list_playlists: readPlaylists,
    async save_playlist({ path, name, description, owner, tracks, coverB64 }) {
      const taken = new Set((await entries("playlists")).map(([key]) => key));
      await writePlaylist({
        path: path || freeName(taken, name, "play"),
        name,
        description,
        owner,
        tracks,
        cover_b64: coverB64 ?? null,
      });
    },
    delete_playlist: ({ path }) => remove("playlists", path),
    list_artists: () => kvGet("artists", []),
    async save_artist({ originalName, name, imageB64, bio }) {
      const old = originalName ?? name;
      const artists = (await kvGet("artists", [])).filter((a) => a.name !== old && a.name !== name);
      artists.push({ name, image_b64: imageB64 ?? "", bio });
      artists.sort((a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase()));
      await kvSet("artists", artists);
      if (old !== name) {
        for (const record of await allRecords()) {
          if (record.meta.artist === old) {
            record.meta.artist = name;
            await put("tracks", record.path, record);
          }
        }
      }
    },
    get_recents: () => kvGet("recents", []),
    async push_recent({ kind, key }) {
      const recents = (await kvGet("recents", [])).filter((r) => !(r.kind === kind && r.key === key));
      recents.unshift({ kind, key });
      await kvSet("recents", recents.slice(0, 12));
    },
    async get_settings() {
      return { ...defaults, ...(await kvGet("settings", {})) };
    },
    async save_settings({ jamendoClientId, captionsEnabled, volumeBalancing }) {
      const settings = { ...defaults, ...(await kvGet("settings", {})) };
      if (jamendoClientId != null) settings.jamendo_client_id = jamendoClientId.trim();
      settings.captions_enabled = captionsEnabled ?? settings.captions_enabled;
      settings.volume_balancing = volumeBalancing ?? settings.volume_balancing;
      await kvSet("settings", settings);
      return settings;
    },
    async starter_set_status() {
      const taken = await trackNames();
      return STARTERS.filter((name) => taken.has(name));
    },
    async import_starter_set() {
      const added = [];
      const taken = await trackNames();
      for (const name of STARTERS) {
        if (!taken.has(name)) {
          const response = await fetch(new URL("starter/" + name, document.baseURI));
          if (!response.ok) throw new Error("Starter import unavailable");
          await saveMus(name, parseMus(await response.arrayBuffer()));
        }
        added.push(toTrack(await get("tracks", name)));
      }
      return added;
    },
    ensure_dir: async () => null,
    share_file: async ({ path }) => path,

    async load_track({ path, resumeAt }) {
      const record = await get("tracks", path);
      const blob = await get("audio", path);
      if (!record || !blob) throw new Error("Invalid track path.");
      const resume = Number.isFinite(resumeAt) && resumeAt >= 0 ? resumeAt : null;
      setMediaSession(record);
      await loadSource(blob, { path }, resume ?? 0, resume === null);
    },
    async load_stream({ url }) {
      if (!url.startsWith("https://")) throw new Error("Only HTTPS streams are supported.");
      await loadSource(url, { path: null }, 0, true);
    },
    async player_play() {
      if (current) await audio.play();
    },
    async player_pause() {
      audio.pause();
    },
    async player_stop() {
      audio.pause();
      current = null;
      audio.removeAttribute("src");
      audio.load();
      await kvSet("playback", null);
      broadcast();
    },
    async player_seek({ secs }) {
      if (!Number.isFinite(secs) || secs < 0) throw new Error("Invalid position.");
      if (!current) return;
      if (audio.ended) await audio.play();
      audio.currentTime = secs;
    },
    async player_volume({ volume }) {
      audio.volume = Math.min(1, Math.max(0, volume));
    },
    active_playback: async () => status(),
    get_playback_checkpoint: () => kvGet("playback", null),

    async export_backup({ dest }) {
      const items = [];
      let songs = 0;
      for (const record of await allRecords()) {
        const blob = await get("audio", record.path);
        const mus = encodeMus({
          meta: record.meta,
          cover: fromB64(record.cover_b64),
          audio: new Uint8Array(await blob.arrayBuffer()),
        });
        items.push([record.path, new Uint8Array(await mus.arrayBuffer())]);
        songs++;
      }
      for (const playlist of await readPlaylists()) {
        const { path, ...value } = playlist;
        items.push(["Playlists/" + path, encoder.encode(JSON.stringify(value, null, 2))]);
      }
      items.push(["artists.json", encoder.encode(JSON.stringify(await kvGet("artists", []), null, 2))]);
      download(zipStore(items), dest || "offy-backup.zip");
      return songs;
    },
    async import_backup({ src }) {
      const summary = { songs_added: 0, songs_skipped: 0, playlists_added: 0, artists_added: 0 };
      const entriesList = readZip(await fileOf(src).arrayBuffer());
      const taken = await trackNames();
      const knownPlaylists = new Set((await entries("playlists")).map(([key]) => key));
      for (const entry of entriesList) {
        const data = await entry.read();
        if (entry.name === "artists.json") {
          const artists = await kvGet("artists", []);
          for (const artist of JSON.parse(decoder.decode(data))) {
            if (artists.every((a) => a.name !== artist.name)) {
              artists.push(artist);
              summary.artists_added++;
            }
          }
          await kvSet("artists", artists);
        } else if (entry.name.startsWith("Playlists/") && entry.name.endsWith(".play")) {
          const name = entry.name.slice("Playlists/".length);
          if (!name.includes("/") && !knownPlaylists.has(name)) {
            await put("playlists", name, JSON.parse(decoder.decode(data)));
            summary.playlists_added++;
          }
        } else if (entry.name.endsWith(".mus") && !entry.name.includes("/")) {
          if (taken.has(entry.name)) summary.songs_skipped++;
          else {
            await saveMus(entry.name, parseMus(data.buffer.slice(data.byteOffset, data.byteOffset + data.byteLength)));
            summary.songs_added++;
          }
        }
      }
      return summary;
    },

    async jamendo_search({ query }) {
      const key = await jamendoKey();
      if (!key) throw new Error("no_client_id");
      const params = new URLSearchParams({
        client_id: key,
        format: "json",
        limit: "30",
        include: "musicinfo",
        audioformat: "mp32",
        imagesize: "300",
      });
      if (query.trim()) params.set("search", query.trim());
      else params.set("order", "popularity_week");
      const response = await fetch("https://api.jamendo.com/v3.0/tracks/?" + params);
      if (!response.ok) throw new Error("Jamendo returned HTTP " + response.status);
      const body = await response.json();
      if (body.headers.status !== "success") throw new Error(body.headers.error_message);
      return body.results.map((t) => ({
        id: t.id,
        title: t.name,
        artist: t.artist_name,
        album: t.album_name || "",
        duration_secs: t.duration,
        cover_url: t.album_image || "",
        stream_url: t.audio || "",
        download_url: t.audiodownload || "",
        download_allowed: !!t.audiodownload_allowed,
        license_url: t.license_ccurl || "",
      }));
    },
    async jamendo_download({ track }) {
      if (!track.download_allowed || !track.download_url.startsWith("https://")) {
        throw new Error("The artist does not allow downloading this track.");
      }
      let audioBytes;
      try {
        const response = await fetch(track.download_url);
        if (!response.ok) throw new Error("Jamendo returned HTTP " + response.status);
        audioBytes = new Uint8Array(await response.arrayBuffer());
      } catch (error) {
        throw new Error("The browser blocked this download. Use the Offy desktop app to save it.");
      }
      let cover = new Uint8Array();
      try {
        cover = new Uint8Array(await (await fetch(track.cover_url)).arrayBuffer());
      } catch (error) {
        void error;
      }
      const name = freeName(await trackNames(), track.title, "mus");
      await saveMus(name, {
        meta: { title: track.title, artist: track.artist, album: track.album, duration_secs: track.duration_secs },
        cover,
        audio: audioBytes,
      });
      const downloaded = await kvGet("jamendo", []);
      downloaded.push([track.id, name]);
      await kvSet("jamendo", downloaded);
    },
    async jamendo_downloaded() {
      const taken = await trackNames();
      return (await kvGet("jamendo", [])).filter(([, name]) => taken.has(name)).map(([id]) => id);
    },

    async lookup_track_lyrics({ path, requestId }) {
      const missing = { source: "missing", cues: [], duration_secs: null };
      const record = await get("tracks", path);
      if (!record) throw new Error("Invalid track path.");
      const duration = record.meta.duration_secs;
      const saved = record.meta.lyrics;
      if (saved) {
        return {
          source: saved.lrclib_duration_secs != null ? "lrclib" : "file",
          cues: parseLrc(saved.lrc, duration),
          duration_secs: saved.lrclib_duration_secs ?? null,
        };
      }
      const settings = { ...defaults, ...(await kvGet("settings", {})) };
      if (!settings.captions_enabled) return missing;
      const params = new URLSearchParams({ track_name: record.meta.title, artist_name: record.meta.artist });
      let results;
      try {
        const response = await fetch("https://lrclib.net/api/search?" + params);
        if (!response.ok) throw new Error("LRCLIB lookup failed (HTTP " + response.status + ")");
        results = await response.json();
      } catch (error) {
        if (String(error.message).startsWith("LRCLIB")) throw error;
        throw new Error("Could not reach LRCLIB. Check your connection and try again.");
      }
      if (cancelled.delete(String(requestId))) throw new Error("Lyrics request cancelled.");
      const found = results.find(
        (item) =>
          item.syncedLyrics &&
          item.duration != null &&
          item.trackName.toLowerCase() === record.meta.title.toLowerCase() &&
          item.artistName.toLowerCase() === record.meta.artist.toLowerCase() &&
          Math.abs(item.duration - duration) <= 3
      );
      if (!found) return missing;
      const fresh = await get("tracks", path);
      if (fresh && !fresh.meta.lyrics) {
        fresh.meta.lyrics = { lrc: found.syncedLyrics, lrclib_duration_secs: found.duration };
        await put("tracks", path, fresh);
      }
      return { source: "lrclib", cues: parseLrc(found.syncedLyrics, duration), duration_secs: found.duration };
    },
    async cancel_lyrics_request({ requestId }) {
      cancelled.add(String(requestId));
    },
  };

  const stat = (path) => {
    const file = fileOf(path);
    return {
      isFile: true,
      isDirectory: false,
      isSymlink: false,
      size: file.size,
      mtime: null,
      atime: null,
      birthtime: null,
      readonly: false,
      fileAttributes: null,
      dev: null,
      ino: null,
      mode: null,
      nlink: null,
      uid: null,
      gid: null,
      rdev: null,
      blksize: null,
      blocks: null,
    };
  };

  const plugin = async (name, args) => {
    switch (name) {
      case "plugin:dialog|open":
        return pick(args.options || {});
      case "plugin:dialog|save":
        return (args.options && args.options.defaultPath) || "offy-backup.zip";
      case "plugin:fs|read_file":
        return fileOf(args.path).arrayBuffer();
      case "plugin:fs|stat":
        return stat(args.path);
      case "plugin:event|listen": {
        const id = ++callbackSeq;
        const list = listeners.get(args.event) || [];
        list.push({ id, handler: args.handler });
        listeners.set(args.event, list);
        return id;
      }
      case "plugin:event|unlisten":
        listeners.set(
          args.event,
          (listeners.get(args.event) || []).filter((l) => l.id !== args.eventId)
        );
        return null;
      case "plugin:opener|open_url":
        window.open(args.url, "_blank", "noopener");
        return null;
      case "plugin:window|get_all_windows":
        return ["main"];
      case "plugin:window|is_maximized":
      case "plugin:window|is_fullscreen":
      case "plugin:window|is_minimized":
        return false;
      default:
        return null;
    }
  };

  const invoke = async (name, args = {}) => {
    try {
      if (name.startsWith("plugin:")) return await plugin(name, args);
      const handler = cmd[name];
      if (!handler) throw new Error("Unknown command " + name);
      return await handler(args);
    } catch (error) {
      throw String(error && error.message ? error.message : error);
    }
  };

  window.__TAURI_INTERNALS__ = {
    invoke,
    transformCallback(callback, once) {
      const id = ++callbackSeq;
      callbacks.set(id, (payload) => {
        if (once) callbacks.delete(id);
        return callback && callback(payload);
      });
      return id;
    },
    unregisterCallback: (id) => callbacks.delete(id),
    convertFileSrc: (path) => path,
    metadata: {
      currentWindow: { label: "main" },
      currentWebview: { windowLabel: "main", label: "main" },
    },
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener(event, id) {
      listeners.set(
        event,
        (listeners.get(event) || []).filter((l) => l.id !== id)
      );
    },
  };
  window.__OFFY_WEB__ = true;
})();
