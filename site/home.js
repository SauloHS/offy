(() => {
  const TRACKS = [
    {
      title: "Window Seat",
      note: "Electric keys, bass & brushes",
      seconds: 60,
      cover: "ep/window-seat.webp",
      alt: "Cover of Window Seat: a low sun over a ridge and a teal sea",
      source: "app/starter/offy-pocket-atlas-01-window-seat.mus",
    },
    {
      title: "Switchyard",
      note: "Drum machine & mallets",
      seconds: 66,
      cover: "ep/switchyard.webp",
      alt: "Cover of Switchyard: rail tracks crossing in a dark teal yard",
      source: "app/starter/offy-pocket-atlas-02-switchyard.mus",
    },
    {
      title: "Lantern Ferry",
      note: "Plucked strings, cello & winds",
      seconds: 61,
      cover: "ep/lantern-ferry.webp",
      alt: "Cover of Lantern Ferry: paper lanterns drifting over dusk water",
      source: "app/starter/offy-pocket-atlas-03-lantern-ferry.mus",
    },
  ];

  const DOWNLOADS = {
    windows: { name: "Windows", file: "Offy-Setup.exe", size: "11.4 MB" },
    linux: { name: "Linux", file: "offy_0.2.2_amd64.deb", size: "10.1 MB" },
    android: { name: "Android", file: "Offy.apk", size: "17.2 MB" },
  };

  const clock = (seconds) => `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;

  const detect = () => {
    const agent = navigator.userAgent;
    if (/Android/i.test(agent)) return "android";
    if (/Windows/i.test(agent)) return "windows";
    if (/iPhone|iPad|Macintosh/i.test(agent)) return "other";
    if (/Linux|X11/i.test(agent)) return "linux";
    return "other";
  };

  const markSystem = () => {
    const system = detect();
    const primary = document.getElementById("primary");
    const fine = document.getElementById("fine");
    if (system === "other") {
      fine.textContent = "Offy has no macOS or iOS app yet. The web player works in any browser.";
      return;
    }
    const panel = document.querySelector(`.panel[data-os="${system}"]`);
    const item = DOWNLOADS[system];
    panel.classList.add("is-yours");
    primary.textContent = `Download for ${item.name}`;
    primary.href = panel.querySelector("a.btn").href;
    fine.textContent = `${item.file}, ${item.size}. Free, version 0.2.2.`;
  };

  const readMus = async (url) => {
    const response = await fetch(url);
    if (!response.ok) throw new Error("Could not load the track.");
    const bytes = new Uint8Array(await response.arrayBuffer());
    const view = new DataView(bytes.buffer);
    const meta = view.getUint32(5, true);
    const cover = view.getUint32(9, true);
    const audio = view.getUint32(13, true);
    const start = 21 + meta + cover;
    return new Blob([bytes.subarray(start, start + audio)], { type: "audio/mpeg" });
  };

  const setupPlayer = () => {
    const root = document.getElementById("ep");
    const cover = document.getElementById("cover");
    const image = document.getElementById("cover-img");
    const list = document.getElementById("tracks");
    const audio = new Audio();
    const urls = new Map();
    let index = 0;
    let loaded = -1;

    const rows = TRACKS.map((track, i) => {
      const item = document.createElement("li");
      const button = document.createElement("button");
      button.type = "button";
      button.className = "track sq";
      button.dataset.r = "22";
      button.setAttribute("aria-pressed", "false");
      button.innerHTML =
        `<span class="track-title"></span><span class="track-note"></span>` +
        `<span class="track-time"><span class="bars" aria-hidden="true"><i></i><i></i><i></i></span><span></span></span>`;
      button.querySelector(".track-title").textContent = track.title;
      button.querySelector(".track-note").textContent = track.note;
      button.querySelector(".track-time > span:last-child").textContent = clock(track.seconds);
      button.addEventListener("click", () => toggle(i));
      item.append(button);
      list.append(item);
      return button;
    });

    const render = () => {
      const track = TRACKS[index];
      const playing = !audio.paused && !audio.ended;
      if (!image.src.endsWith(track.cover)) {
        image.src = track.cover;
      }
      image.alt = track.alt;
      cover.setAttribute("aria-label", `${playing ? "Pause" : "Play"} ${track.title}`);
      root.classList.toggle("is-playing", playing);
      cover.classList.toggle("is-live", loaded === index);
      rows.forEach((row, i) => row.setAttribute("aria-pressed", String(i === index)));
    };

    const source = async (i) => {
      if (!urls.has(i)) urls.set(i, URL.createObjectURL(await readMus(TRACKS[i].source)));
      return urls.get(i);
    };

    const toggle = async (i) => {
      if (i === index && loaded === i) {
        if (audio.paused) await audio.play();
        else audio.pause();
        return;
      }
      index = i;
      loaded = -1;
      cover.style.setProperty("--p", "0");
      render();
      audio.src = await source(i);
      loaded = i;
      await audio.play();
      render();
    };

    audio.addEventListener("timeupdate", () => {
      const total = audio.duration || TRACKS[index].seconds;
      cover.style.setProperty("--p", String(Math.min(100, (audio.currentTime / total) * 100)));
    });
    audio.addEventListener("play", render);
    audio.addEventListener("pause", render);
    audio.addEventListener("ended", () => {
      if (index < TRACKS.length - 1) toggle(index + 1);
      else {
        loaded = -1;
        cover.style.setProperty("--p", "0");
        render();
      }
    });

    cover.addEventListener("click", () => toggle(index));
    render();
  };

  markSystem();
  setupPlayer();
})();
