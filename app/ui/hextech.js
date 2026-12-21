/* Bat Signal LoL : cadre art déco Hextech dessiné en SVG autour d'un élément .hx.
   HX.frame(el, { cut: 14, ornament: true }) */
(function () {
  let uid = 0;
  const NS = "http://www.w3.org/2000/svg";
  const el = (n, a) => { const e = document.createElementNS(NS, n); for (const k in a) e.setAttribute(k, a[k]); return e; };
  const oct = (x, y, w, h, c) =>
    `M${x + c},${y} H${x + w - c} L${x + w},${y + c} V${y + h - c} L${x + w - c},${y + h} H${x + c} L${x},${y + h - c} V${y + c} Z`;
  const diamond = (cx, cy, r) => `M${cx},${cy - r} L${cx + r},${cy} L${cx},${cy + r} L${cx - r},${cy} Z`;

  function frame(host, opts) {
    opts = Object.assign({ cut: 14, ornament: true, accent: "#0ac8b9" }, opts || {});
    const id = "hxg" + (++uid);
    const svg = el("svg", { class: "hx-frame", "aria-hidden": "true" });
    host.classList.add("hx");
    host.style.setProperty("--cut", opts.cut + "px");
    const smoke = document.createElement("div");
    smoke.className = "smoke"; smoke.append(document.createElement("i"));
    host.prepend(smoke);
    host.prepend(svg);

    function draw() {
      const w = host.clientWidth, h = host.clientHeight, c = opts.cut;
      svg.setAttribute("viewBox", `0 0 ${w} ${h}`);
      svg.textContent = "";
      const defs = el("defs", {});
      const gold = el("linearGradient", { id: id + "g", x1: "0", y1: "0", x2: "1", y2: "1" });
      [["0", "#f0e6d2"], [".3", "#c8aa6e"], [".7", "#785a28"], ["1", "#c8aa6e"]].forEach(([o, col]) =>
        gold.append(el("stop", { offset: o, "stop-color": col })));
      const bg = el("linearGradient", { id: id + "b", x1: "0", y1: "0", x2: "0", y2: "1" });
      [["0", "#0d1a2e"], ["1", "#010a13"]].forEach(([o, col]) => bg.append(el("stop", { offset: o, "stop-color": col })));
      const glow = el("radialGradient", { id: id + "r", cx: ".5", cy: "1.1", r: ".9" });
      glow.append(el("stop", { offset: "0", "stop-color": opts.accent, "stop-opacity": ".22" }));
      glow.append(el("stop", { offset: "1", "stop-color": opts.accent, "stop-opacity": "0" }));
      defs.append(gold, bg, glow);
      const clip = el("clipPath", { id: id + "c" });
      clip.append(el("path", { d: oct(1, 1, w - 2, h - 2, c) }));
      const corners = el("clipPath", { id: id + "k" });
      [[-6, -6], [w - 44, -6], [-6, h - 44], [w - 44, h - 44]].forEach(([x, y]) => corners.append(el("rect", { x, y, width: 50, height: 50 })));
      defs.append(clip, corners);
      svg.append(defs);

      // fond
      svg.append(el("path", { d: oct(1, 1, w - 2, h - 2, c), fill: `url(#${id}b)` }));
      svg.append(el("path", { d: oct(1, 1, w - 2, h - 2, c), fill: `url(#${id}r)` }));
      // les trois formes du langage Hextech (carré, losange, cercle), gravées en filigrane
      if (opts.watermark !== false) {
        const g = el("g", { "clip-path": `url(#${id}c)`, fill: "none", stroke: "#c8aa6e", "stroke-opacity": ".07", "stroke-width": "1.2" });
        const cx = w * .82, cy = h * .8, r = Math.min(w, h) * .34;
        g.append(el("circle", { cx, cy, r }));
        g.append(el("circle", { cx, cy, r: r * .78, "stroke-dasharray": "2 5" }));
        g.append(el("path", { d: diamond(cx, cy, r * 1.05) }));
        g.append(el("rect", { x: cx - r * .74, y: cy - r * .74, width: r * 1.48, height: r * 1.48 }));
        svg.append(g);
      }
      // filet extérieur doré
      svg.append(el("path", { d: oct(1, 1, w - 2, h - 2, c), fill: "none", stroke: `url(#${id}g)`, "stroke-width": "2", class: "draw", pathLength: "1" }));
      // filet intérieur fin
      const i = 6;
      svg.append(el("path", { d: oct(1 + i, 1 + i, w - 2 - 2 * i, h - 2 - 2 * i, Math.max(c - 4, 4)),
        fill: "none", stroke: "#c8aa6e", "stroke-opacity": ".42", "stroke-width": "1", class: "draw fade", pathLength: "1" }));
      // équerres de métal aux quatre coins (fer forgé, sans toucher au reste du cadre)
      svg.append(el("path", { d: oct(-3, -3, w + 6, h + 6, c + 4), fill: "none", stroke: "#f0e6d2", "stroke-opacity": ".85", "stroke-width": "1.3",
        "clip-path": `url(#${id}k)`, class: "fade" }));
      if (opts.ornament) {
        // losanges aux 4 coins coupés
        const k = c / 2 + 1;
        [[k, k], [w - k, k], [k, h - k], [w - k, h - k]].forEach(([x, y]) =>
          svg.append(el("path", { d: diamond(x, y, 3), fill: "#f0e6d2", class: "fade" })));
        // ornement central en haut : losange + traits
        const cx = w / 2;
        svg.append(el("path", { d: `M${cx - 26},1 H${cx - 7} M${cx + 7},1 H${cx + 26}`, stroke: "#f0e6d2", "stroke-width": "2", class: "fade" }));
        svg.append(el("path", { d: diamond(cx, 1, 5), fill: "#010a13", stroke: "#f0e6d2", "stroke-width": "1.4", class: "fade" }));
        svg.append(el("path", { d: diamond(cx, 1, 1.8), fill: opts.accent, class: "fade" }));
        // petit repère en bas
        svg.append(el("path", { d: diamond(cx, h - 1, 3), fill: "#c8aa6e", class: "fade" }));
      }
    }
    draw();
    if (window.ResizeObserver) new ResizeObserver(draw).observe(host);
    return { redraw: draw };
  }

  window.HX = { frame };
})();
