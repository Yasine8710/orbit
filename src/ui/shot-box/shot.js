// What shows after a screenshot. Orbit sends the picture ("shot-show"), then what happened to it ("shot-state": copied, saved,
// failed), and tells when the pointer is on the box ("shot-over"), because the window itself lets clicks through.
(() => {
  const stage = document.body, calm = matchMedia("(prefers-reduced-motion: reduce)").matches;
  const T = calm ? 0.01 : 1, SPRING = "cubic-bezier(.2,1.2,.4,1)", OUT = "cubic-bezier(.16,1,.3,1)";
  const tr = window.orbit.tr, W = () => innerWidth, H = () => innerHeight;
  const keep = (v, a, b) => Math.min(Math.max(v, a), Math.max(a, b));
  const go = (el, frames, ms, easing = OUT, delay = 0) => el.animate(frames, { duration: ms * T, easing, delay: delay * T, fill: "both" });
  const free = (a) => a.finished.then((x) => x.cancel(), () => {}); // hands the element back to its own styles
  const later = (ms) => new Promise((r) => setTimeout(r, ms * T));
  const ICONS = {
    save: '<path d="M12 4v10.5M7.5 10.5 12 15l4.5-4.5M4.5 15.5v2.5a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2v-2.5"/>',
    folder: '<path d="M3.5 7.5a2 2 0 0 1 2-2h4l2 2.5h7a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z"/>',
    text: '<path d="M4 8V6a2 2 0 0 1 2-2h2M16 4h2a2 2 0 0 1 2 2v2M20 16v2a2 2 0 0 1-2 2h-2M8 20H6a2 2 0 0 1-2-2v-2M8.5 9h7M12 9v6.5"/>',
    close: '<path d="M6.5 6.5l11 11M17.5 6.5l-11 11"/>',
  };
  const OK = "m5.5 12.5 4.2 4.2L18.5 7.5", BAD = "M12 5.5v8M12 18.2v.3";
  const icon = (n) => `<svg class="ic" viewBox="0 0 24 24" aria-hidden="true">${ICONS[n]}</svg>`;
  const TICK = `<svg class="tick" viewBox="0 0 24 24" aria-hidden="true"><path pathLength="1" stroke-dasharray="1" d="${OK}"/></svg>`;
  const STATUS = '<div class="st" role="status" data-notr></div>';
  const act = (n, label, cls = "ib") => `<button class="${cls}" type="button" data-act="${n}" aria-label="${label}">${icon(n)}</button>`;
  const ACTS = (cls) => act("save", "Save", cls) + act("text", "Read its text", cls) + act("close", "Close", cls);
  const make = (html) => {
    const t = document.createElement("template");
    t.innerHTML = html.trim();
    return t.content.firstChild;
  };

  // Text comes in one word at a time, like the voice bubble. Translated first: single words are not in the tables.
  function words(el, text) {
    el.textContent = "";
    const t = tr(text), rtl = /[\u0590-\u08ff]/.test(t); // separate blocks would line up left to right, so these come in whole
    (rtl ? [t] : t.split(" ")).forEach((w, i) => {
      if (i) el.append(" ");
      const s = document.createElement("span");
      s.textContent = w;
      el.append(s);
      go(s, [{ opacity: 0, transform: "translateY(7px)", filter: "blur(2px)" }, { opacity: 1, transform: "none", filter: "none" }], 280, OUT, i * 70);
    });
  }
  // Runs a change that may alter the element's width, and glides from the old width to the new one.
  function glide(el, change, ms = 340, easing = "cubic-bezier(.25,1.15,.4,1)") {
    const from = el.offsetWidth;
    change();
    const to = el.offsetWidth;
    if (from !== to) el.animate([{ width: from + "px" }, { width: to + "px" }], { duration: ms * T, easing });
  }
  function status({ saved, failed, copied }) {
    if (saved) return "Saved";
    if (failed) return copied ? "Copied only" : "Not saved";
    return copied ? "Copied" : "Could not copy";
  }
  const last = (path) => path.split(/[\\/]/).pop();

  // The picture itself travels from where it was taken. `whole`: it ends uncropped.
  function fly(shot, to, radius, ms, done, whole) {
    const f = make('<div class="fly"></div>'), r = shot.rect;
    const k = Math[whole ? "min" : "max"](to.w / r.w, to.h / r.h);
    const at = (q) => ({ left: q.x + "px", top: q.y + "px", width: q.w + "px", height: q.h + "px" });
    f.style.backgroundImage = shot.url;
    stage.append(f);
    const end = () => { done(); f.remove(); };
    go(f, [
      { ...at(r), borderRadius: "6px", backgroundSize: `${r.w}px ${r.h}px`, backgroundPosition: "0px 0px", boxShadow: "0 0 0 2px #2a62d0, 0 0 0 rgba(0,0,0,0)" },
      { ...at(to), borderRadius: radius, backgroundSize: `${r.w * k}px ${r.h * k}px`, backgroundPosition: `${(to.w - r.w * k) / 2}px ${whole ? (to.h - r.h * k) / 2 : 0}px`, boxShadow: "0 0 0 0px #2a62d0, 0 10px 24px rgba(0,0,0,.18)" },
    ], ms, "cubic-bezier(.3,.9,.2,1)").finished.then(end, end);
  }
  // Below the area's right corner, or above it when there is no room.
  const near = (r, w, h) => ({
    x: keep(r.x + r.w - w * 0.35, 14, W() - w - 14),
    y: keep(r.y + r.h + 14 - (r.y + r.h + h > H() - 14 ? h + 28 : 0), 14, H() - h - 14),
  });
  const fit = (r, w, h, min) => {
    const k = Math.min(w / r.w, h / r.h);
    return { w: Math.round(Math.max(min, r.w * k)), h: Math.round(Math.max(64, r.h * k)) };
  };
  const gone = (el, frames, ms = 220) => go(el, frames, ms, "cubic-bezier(.4,0,1,1)").finished.catch(() => {});
  const shrink = (b) => gone(b, [{ opacity: 1, transform: "none" }, { opacity: 0, transform: "scale(.86)" }]);

  // Each design builds its box, says when it can show a status (land, ms) and how it does it, and how it leaves.
  const DESIGNS = {
    lift(shot) {
      const w = 264, ih = Math.round(keep((w - 12) * shot.rect.h / shot.rect.w, 70, 170)), p = near(shot.rect, w, ih + 58), size = `${shot.w} × ${shot.h}`;
      const b = make(`<div class="box mat lift" style="left:${p.x}px;top:${p.y}px"><div class="img" style="height:${ih}px;visibility:hidden"></div><div class="cap">${TICK}<div class="txt">${STATUS}<div class="sub" data-notr>${size}</div></div><div class="acts">${ACTS("ib")}</div></div></div>`);
      const img = b.querySelector(".img"), st = b.querySelector(".st"), sub = b.querySelector(".sub");
      stage.append(b);
      fly(shot, { x: p.x + 6, y: p.y + 6, w: w - 12, h: ih }, "9px", 620, () => (img.style.visibility = ""));
      go(b, [{ opacity: 0, transform: "translateY(14px) scale(.96)" }, { opacity: 1, transform: "none" }], 460, SPRING, 230);
      b.querySelectorAll(".ib").forEach((x, i) => go(x, [{ opacity: 0, transform: "translateY(8px)" }, { opacity: 1, transform: "none" }], 380, SPRING, 520 + i * 55));
      return {
        b, land: 480,
        show(t) {
          words(st, t);
          let s = shot.failed ? tr("Folder unavailable") : size;
          if (shot.saved) s = shot.folder;
          if (sub.textContent !== s) {
            sub.textContent = sub.title = s;
            go(sub, [{ opacity: 0 }, { opacity: 1 }], 300);
          }
        },
        leave: () => gone(b, [{ opacity: 1, transform: "none" }, { opacity: 0, transform: "translateY(10px) scale(.96)" }]),
      };
    },

    inplace(shot) {
      const r = shot.rect, below = r.y + r.h + 58 < H();
      const label = (n, text) => `<button class="tb" type="button" data-act="${n}">${icon(n)}<span>${text}</span></button>`;
      const b = make(`<div class="box inplace" style="left:${r.x}px;top:${r.y}px;width:${r.w}px;height:${r.h}px"><div class="out"></div><div class="fr"><i></i></div><div class="edge">${TICK}${STATUS}</div><div class="bar mat" style="${below ? "top:calc(100% + 10px)" : "bottom:12px"}">${label("save", "Save")}${label("text", "Read its text")}<div class="sep"></div>${act("close", "Close")}</div></div>`);
      const st = b.querySelector(".st"), edge = b.querySelector(".edge"), bar = b.querySelector(".bar"), out = b.querySelector(".out");
      // The frame's label sits on its top edge; at the very top of the screen it goes just inside.
      if (r.y < 14) edge.style.top = "6px";
      stage.append(b);
      const place = () => {
        const half = bar.offsetWidth / 2;
        bar.style.left = keep(r.x + r.w / 2, half + 12, W() - half - 12) - half - r.x + "px";
      };
      place();
      go(out, [{ opacity: 1 }, { opacity: 0 }], 420);
      go(b.querySelector("i"), [{ transform: "translateX(-110%)" }, { transform: "translateX(330%)" }], 720, "cubic-bezier(.4,0,.3,1)");
      go(b.querySelector(".fr"), [{ transform: "scale(1)" }, { transform: "scale(.985)", offset: 0.35 }, { transform: "scale(1)" }], 460);
      go(bar, [{ opacity: 0, transform: `translateY(${below ? -18 : 14}px) scale(.94)` }, { opacity: 1, transform: "none" }], 460, SPRING, 240);
      return {
        b, land: 0, area: [bar],
        show(t) {
          glide(edge, () => words(st, shot.saved ? "Saved in " + shot.folder : t));
          requestAnimationFrame(place); // the first button's name may have changed
        },
        leave() {
          out.remove();
          gone(bar, [{ opacity: 1, transform: "none" }, { opacity: 0, transform: "translateY(-12px)" }], 180);
          gone(edge, [{ opacity: 1 }, { opacity: 0 }], 160);
          return gone(b, [{ opacity: 1, transform: "none" }, { opacity: 0, transform: "scale(1.02)" }], 260);
        },
      };
    },

    halo(shot) {
      const f = fit(shot.rect, 240, 158, 228), w = f.w + 18, h = f.h + 30, p = near(shot.rect, w, h + 20), R = 18;
      const d = `M30 ${h}H${R}A${R} ${R} 0 0 1 0 ${h - R}V${R}A${R} ${R} 0 0 1 ${R} 0H${w - R}A${R} ${R} 0 0 1 ${w} ${R}V${h - R}A${R} ${R} 0 0 1 ${w - R} ${h}H30`;
      const b = make(`<div class="box halo" style="left:${p.x}px;top:${p.y}px;width:${w}px;height:${h}px"><div class="face mat"></div><div class="img whole" style="width:${f.w}px;height:${f.h}px;visibility:hidden"></div><svg class="ov" width="${w}" height="${h}" aria-hidden="true"><path class="tk" pathLength="1" stroke-dasharray="1" d="${d}"/></svg><div class="dot"></div><div class="pl mat">${TICK}${STATUS}</div><div class="acts mat">${ACTS("ib")}</div></div>`);
      const img = b.querySelector(".img"), pl = b.querySelector(".pl"), st = b.querySelector(".st"), dot = b.querySelector(".dot");
      dot.style.offsetPath = `path("${d}")`;
      stage.append(b);
      fly(shot, { x: p.x + 9, y: p.y + 9, w: f.w, h: f.h }, "11px", 600, () => (img.style.visibility = ""), true);
      go(b.querySelector(".face"), [{ opacity: 0, transform: "scale(.94)" }, { opacity: 1, transform: "none" }], 420, SPRING, 300);
      go(b.querySelector(".acts"), [{ opacity: 0, transform: "translateY(-10px) scale(.9)" }, { opacity: 1, transform: "none" }], 420, SPRING, 900);
      go(pl, [{ opacity: 0, transform: "scale(.5)" }, { opacity: 1, transform: "none" }], 420, SPRING, 1330);
      go(b.querySelector(".tk"), [{ strokeDashoffset: 1, opacity: 1 }, { strokeDashoffset: 0, opacity: 1, offset: 0.7 }, { strokeDashoffset: 0, opacity: 0 }], 1250, "linear", 520);
      go(dot, [{ offsetDistance: "0%", opacity: 0, transform: "scale(.3)" }, { offsetDistance: "6%", opacity: 1, transform: "none", offset: 0.08 }, { offsetDistance: "94%", opacity: 1, transform: "none", offset: 0.92 }, { offsetDistance: "100%", opacity: 0, transform: "scale(1.8)" }], 875, "cubic-bezier(.45,.05,.35,1)", 520);
      return { b, land: 1380, show: (t) => glide(pl, () => words(st, t)), leave: () => shrink(b) };
    },

    coin(shot) {
      const p = near(shot.rect, 262, 64);
      const b = make(`<div class="box coin" style="left:${p.x}px;top:${p.y}px;width:262px;height:64px"><div class="strip mat">${TICK}${STATUS}<div class="acts">${ACTS("ib")}</div></div><div class="disc mat" style="opacity:0"><div class="img"></div><svg width="64" height="64" aria-hidden="true"><circle class="ar" cx="32" cy="32" r="30"/><circle class="bead" cx="32" cy="2" r="4.5"/></svg></div></div>`);
      const strip = b.querySelector(".strip"), disc = b.querySelector(".disc"), st = b.querySelector(".st"), E = "cubic-bezier(.45,.05,.2,1)";
      st.textContent = tr("Copied"); // so the strip is measured at about its final length
      stage.append(b);
      const len = strip.offsetWidth - 32, turn = (l) => l / 32 * 180 / Math.PI;
      fly(shot, { x: p.x + len + 5, y: p.y + 5, w: 54, h: 54 }, "27px", 480, () => (disc.style.opacity = ""));
      free(go(strip, [{ clipPath: "inset(-40px 100% -40px 100%)", opacity: 0 }, { clipPath: `inset(-40px -40px -40px ${len}px)`, opacity: 1, offset: 0.02 }, { clipPath: "inset(-40px -40px -40px 0px)", opacity: 1 }], 680, E, 460));
      go(disc, [{ transform: `translateX(${len}px) rotate(${turn(len)}deg)` }, { transform: "none" }], 680, E, 460);
      return {
        b, land: 1060,
        show(t) {
          glide(strip, () => words(st, shot.saved ? "Saved in " + last(shot.folder) : t), 380);
          const w = 32 + strip.scrollWidth;
          b.style.width = w + "px";
          b.style.left = keep(p.x, 14, W() - w - 14) + "px";
        },
        leave() {
          const l = strip.offsetWidth - 32;
          go(strip, [{ clipPath: "inset(-40px -40px -40px 0px)" }, { clipPath: `inset(-40px -40px -40px ${l}px)` }], 300, "ease-in");
          return go(disc, [{ transform: "none", opacity: 1 }, { opacity: 1, offset: 0.8 }, { transform: `translateX(${l}px) rotate(${turn(l)}deg) scale(.6)`, opacity: 0 }], 320, "ease-in").finished.catch(() => {});
        },
      };
    },

    moons(shot) {
      const rad = Math.PI / 180, f = fit(shot.rect, 180, 124, 150), w = 292, cx = 146, top = 26, cy = top + f.h * 0.66, rx = 132, ry = Math.max(46, f.h * 0.34 + 30), tilt = -7 * rad;
      const h = Math.round(cy + ry + 62), p = near(shot.rect, w, h), END = [127, 97, 67];
      const at = (deg) => {
        const x = rx * Math.cos(deg * rad), y = ry * Math.sin(deg * rad);
        return { x: cx + x * Math.cos(tilt) - y * Math.sin(tilt), y: cy + x * Math.sin(tilt) + y * Math.cos(tilt), z: Math.sin(deg * rad) };
      };
      const half = (from) => {
        let d = "";
        for (let i = 0; i <= 48; i++) {
          const q = at(from + 180 * i / 48);
          d += (i ? "L" : "M") + q.x.toFixed(1) + " " + q.y.toFixed(1);
        }
        return `<path class="el un" d="${d}"/><path class="el" pathLength="1" stroke-dasharray="1" d="${d}"/>`;
      };
      const moon = (n, label) => `<div class="mn">${act(n, label, "ib nt mat")}</div>`;
      const b = make(`<div class="box moons" style="left:${p.x}px;top:${p.y}px;width:${w}px;height:${h}px"><svg class="ov bk" width="${w}" height="${h}" aria-hidden="true">${half(180)}</svg><div class="img whole mat" style="left:${cx - f.w / 2}px;top:${top}px;width:${f.w}px;height:${f.h}px;visibility:hidden"></div><svg class="ov ft" width="${w}" height="${h}" aria-hidden="true">${half(0)}</svg><div class="mn"><b></b></div>${moon("save", "Save")}${moon("text", "Read its text")}${moon("close", "Close")}<div class="pl mat" style="top:${h - 32}px">${TICK}${STATUS}</div></div>`);
      const img = b.querySelector(".img"), pl = b.querySelector(".pl"), st = b.querySelector(".st"), [bead, ...moons] = b.querySelectorAll(".mn");
      stage.append(b);
      const put = (el, deg, grow) => {
        const q = at(deg);
        el.style.transform = `translate(${q.x}px,${q.y}px) scale(${(0.62 + 0.38 * (q.z + 1) / 2) * grow})`;
        el.style.zIndex = q.z > -0.02 ? 4 : 1; // behind the picture on the far half
      };
      const travel = (el, from, to, ms, delay = 0, fresh = false) => {
        const t0 = performance.now() + delay * T;
        if (fresh) put(el, from, 0.001);
        const step = (now) => {
          if (!b.isConnected) return;
          const k = keep((now - t0) / (ms * T), 0, 1);
          if (now >= t0) put(el, from + (to - from) * (1 - (1 - k) ** 3), fresh ? Math.min(1, k * 5) : 1);
          if (k < 1) requestAnimationFrame(step);
        };
        requestAnimationFrame(step);
      };
      const [bk, ft] = b.querySelectorAll(".el:not(.un)");
      fly(shot, { x: p.x + cx - f.w / 2, y: p.y + top, w: f.w, h: f.h }, "13px", 600, () => (img.style.visibility = ""), true);
      b.querySelectorAll(".el.un").forEach((e) => free(go(e, [{ opacity: 0 }, {}], 400, OUT, 700)));
      go(bk, [{ strokeDashoffset: 1 }, { strokeDashoffset: 0 }], 420, "ease-in", 460);
      go(ft, [{ strokeDashoffset: 1 }, { strokeDashoffset: 0 }], 520, "ease-out", 880);
      travel(bead, 180, 540, 1250, 460, true);
      moons.forEach((e, i) => travel(e, 200, 360 + END[i], 1150, 560 + i * 110, true));
      go(pl, [{ opacity: 0, transform: "translateY(-10px)" }, { opacity: 1, transform: "none" }], 380, SPRING, 1250);
      // The pill says how it went; while the pointer is on an action it says that action's name, like the menu's centre.
      let cur = "", on = null;
      const name = (el) => {
        if (el === on) return;
        on = el;
        glide(pl, () => {
          pl.classList.toggle("name", !!el);
          if (el) st.textContent = el.getAttribute("aria-label");
          else words(st, cur);
        }, 260, OUT);
      };
      b.addEventListener("pointerover", (e) => name(e.target.closest("[data-act]")));
      b.addEventListener("pointerleave", () => name(null));
      return {
        b, land: 1300, out: () => name(null),
        show(t) {
          cur = t;
          on = null;
          glide(pl, () => { pl.classList.remove("name"); words(st, t); }, 260, OUT);
          if (shot.saved) travel(bead, 180, 540, 1200);
        },
        leave() {
          moons.forEach((e, i) => travel(e, END[i], END[i] - 150, 420));
          return later(160).then(() => shrink(b));
        },
      };
    },
  };

  let live = null;
  // The first button saves, then shows the file; when the folder is unavailable it offers another one.
  function saveButton({ b, shot }) {
    const el = b.querySelector('[data-act="save"],[data-act="folder"],[data-act="choose"]');
    let next = shot.failed ? "choose" : "save";
    if (shot.saved) next = "folder";
    if (el.dataset.act === next) return;
    const label = { folder: "Show in folder", choose: "Choose a folder", save: "Save" }[next], text = el.querySelector("span"), pic = el.querySelector("svg");
    el.dataset.act = next;
    el.classList.toggle("on", shot.saved);
    if (text) text.textContent = label;
    else el.setAttribute("aria-label", label);
    pic.innerHTML = ICONS[next === "save" ? "save" : "folder"];
    go(pic, [{ transform: "scale(.4) rotate(-20deg)" }, { transform: "none" }], 420, SPRING);
  }
  // States are shown in the order they happened, each long enough to be read.
  function pump() {
    const l = live;
    if (!l || l.leaving || !l.landed || l.busy || !l.states.length) return;
    Object.assign(l.shot, l.states.shift());
    const bad = !l.shot.saved && (!!l.shot.failed || !l.shot.copied);
    l.b.classList.toggle("bad", bad);
    const path = l.b.querySelector(".tick path");
    path.setAttribute("d", bad ? BAD : OK);
    go(path, [{ strokeDashoffset: 1 }, { strokeDashoffset: 0 }], 340);
    saveButton(l);
    l.show(status(l.shot));
    arm();
    l.busy = true;
    void later(900).then(() => { l.busy = false; pump(); });
  }
  // Leaves on its own, but not while the pointer is on it or a folder is being chosen. 0 seconds: it stays.
  function arm() {
    const l = live;
    if (!l) return;
    clearTimeout(l.timer);
    if (l.secs && !l.over && !l.waiting) l.timer = setTimeout(close, l.secs * 1000);
  }
  async function close() {
    const l = live;
    if (!l || l.leaving) return;
    l.leaving = true;
    clearTimeout(l.timer);
    await l.leave();
    window.orbit.shotClosed();
  }
  // Where the box takes clicks, in the page's pixels. Everything else goes to the app underneath.
  function area() {
    const l = live;
    if (!l) return;
    const rs = (l.area || [l.b, ...l.b.querySelectorAll("button, .acts, .pl")]).map((e) => e.getBoundingClientRect()).filter((r) => r.width);
    if (!rs.length) return;
    const x = Math.min(...rs.map((r) => r.left)) - 4, y = Math.min(...rs.map((r) => r.top)) - 4;
    const a = [x, y, Math.max(...rs.map((r) => r.right)) + 4 - x, Math.max(...rs.map((r) => r.bottom)) + 4 - y].map(Math.round);
    if (String(a) !== l.sent) {
      l.sent = String(a);
      window.orbit.shotArea({ x: a[0], y: a[1], w: a[2], h: a[3], vw: W(), vh: H() });
    }
  }

  window.orbit.onShot((s) => {
    document.body.classList.add("shot");
    for (const id of ["dim", "sel", "size", "hint"]) document.getElementById(id).remove();
    const shot = { rect: s.rect, url: `url("data:image/png;base64,${s.png}")`, w: s.w, h: s.h, folder: s.folder };
    const d = (DESIGNS[s.design] || DESIGNS.lift)(shot);
    live = { ...d, shot, secs: s.seconds, states: [], sent: "" };
    d.b.querySelectorAll(".img").forEach((i) => (i.style.backgroundImage = shot.url));
    d.b.addEventListener("click", (e) => {
      const a = e.target.closest("[data-act]")?.dataset.act;
      if (!a || live.leaving || live.waiting) return;
      if (a === "close") return void close();
      if (a === "save" || a === "choose") live.waiting = true; // until Orbit answers
      window.orbit.shotAct(a);
      if (a === "folder" || a === "text") void close();
    });
    void later(d.land).then(() => { live.landed = true; pump(); });
    arm();
    area();
    setInterval(area, 100);
  });
  window.orbit.onShotState((s) => {
    if (!live) return;
    live.waiting = false;
    if (s.saved || s.failed || "copied" in s) live.states.push(s);
    pump();
    arm();
  });
  window.orbit.onShotOver((over) => {
    if (!live) return;
    live.over = over;
    document.body.classList.toggle("in", over);
    if (!over && live.out) live.out();
    arm();
  });
  window.orbit.onShotClose(close);
})();
