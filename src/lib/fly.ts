// When a download starts, the thumbnail flies on an arc to the Library row of the sidebar,
// shrinking on the way. Duration: 0.32 s × ANIM_SLOW (2).
const ANIM_SLOW = 2;

export function flyThumbnail(src: HTMLImageElement) {
  const target = document.querySelector<HTMLElement>('[data-nav="hist"]');
  if (!target || !src.complete || !src.naturalWidth) return;
  const from = src.getBoundingClientRect();
  const to = target.getBoundingClientRect();
  const img = src.cloneNode() as HTMLImageElement;
  Object.assign(img.style, {
    position: "fixed", left: "0", top: "0", width: `${from.width}px`, height: `${from.height}px`,
    objectFit: "cover", borderRadius: "var(--radius)", zIndex: "200", pointerEvents: "none",
    willChange: "transform",
  });
  document.body.appendChild(img);
  // path of the image center: start, control and end point (quadratic Bézier curve)
  const c0x = from.left + from.width / 2, c0y = from.top + from.height / 2;
  const tx = to.right - 24, ty = to.top + to.height / 2;
  // control point of the arc: up first, then sideways, which gives it swing
  const qx = c0x + (tx - c0x) * 0.15, qy = ty + (c0y - ty) * 0.15;
  const dur = 320 * ANIM_SLOW;
  const t0 = performance.now();

  function step(now: number) {
    const t = Math.min(1, (now - t0) / dur);
    const e = t * t * (3 - 2 * t);
    const cx = (1 - e) ** 2 * c0x + 2 * (1 - e) * e * qx + e * e * tx;
    const cy = (1 - e) ** 2 * c0y + 2 * (1 - e) * e * qy + e * e * ty;
    const scale = 1 - 0.78 * e;
    img.style.transform = `translate(${cx - from.width / 2}px, ${cy - from.height / 2}px) scale(${scale})`;
    if (t < 1) requestAnimationFrame(step);
    else img.remove();
  }
  requestAnimationFrame(step);
}
