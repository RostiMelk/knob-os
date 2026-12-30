/** How close to the start of a part it has to stop, as a share of the window. */
const NEAR = 0.07;
const MS = 600;

/**
 * Eases the page onto a part when it stops right next to its start. The
 * browser's own snapping pulls from much further away, and faster.
 */
export function settle() {
  if (!("onscrollend" in window)) return;
  const still = matchMedia("(prefers-reduced-motion: reduce)");
  let frame = 0;
  let touching = false;

  const stop = () => {
    cancelAnimationFrame(frame);
    frame = 0;
  };
  const ease = (by: number) => {
    const from = scrollY;
    const start = performance.now();
    const step = (now: number) => {
      const t = Math.min(Math.max((now - start) / MS, 0), 1);
      scrollTo({ top: from + by * t * t * (3 - 2 * t), behavior: "instant" });
      frame = t < 1 ? requestAnimationFrame(step) : 0;
    };
    frame = requestAnimationFrame(step);
  };

  for (const kind of ["wheel", "touchstart", "pointerdown", "keydown"]) addEventListener(kind, stop, { passive: true });
  addEventListener("touchstart", () => (touching = true), { passive: true });
  for (const kind of ["touchend", "touchcancel"]) addEventListener(kind, (e) => (touching = (e as TouchEvent).touches.length > 0));
  addEventListener("scrollend", () => {
    if (frame || touching || still.matches) return;
    const room = document.documentElement.scrollHeight - innerHeight - scrollY;
    const parts = document.querySelectorAll(".page, .guide");
    const offs = Array.from(parts, (part) => Math.min(part.getBoundingClientRect().top, room));
    const near = offs.find((off) => Math.abs(off) > 1 && Math.abs(off) < innerHeight * NEAR);
    if (near !== undefined) ease(near);
  });
}
