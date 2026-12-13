// Local envelopes only. Suspended contexts resume on the next user gesture.
const cues = {
  open: [[440, 0, .32], [659.25, .075, .36], [880, .15, .4]],
  click: [[740, 0, .043]],
  nav: [[495, 0, .084], [660, .04, .12]],
  sent: [[587.33, 0, .23], [739.99, .07, .3], [1108.73, .15, .41]],
  close: [[659.25, 0, .16], [440, .07, .24], [330, .13, .22]],
};
let ctx, enabled = false, pending = false, closing = false;
export function sounds(on) {
  enabled = !!on;
  if (!enabled) { pending = false; ctx?.close().catch(() => {}); ctx = null; }
}
export function tone(kind) {
  if (!enabled || !cues[kind] || (closing && kind === "close")) return;
  try {
    ctx ??= new AudioContext();
    if (ctx.state === "suspended" && !navigator.userActivation?.isActive) {
      pending ||= kind === "open";
      return;
    }
    if (ctx.state === "suspended") ctx.resume().catch(() => {});
    if (kind === "close") { closing = true; setTimeout(() => { closing = false; }, 500); }
    for (const [hz, offset, seconds] of cues[kind]) {
      const sound = ctx.createOscillator(), gain = ctx.createGain(), start = ctx.currentTime + offset;
      sound.frequency.value = hz;
      gain.gain.setValueAtTime(.0001, start);
      gain.gain.exponentialRampToValueAtTime(kind === "click" ? .024 : .047, start + .007);
      gain.gain.exponentialRampToValueAtTime(.0001, start + seconds);
      sound.connect(gain).connect(ctx.destination);
      sound.start(start); sound.stop(start + seconds + .01);
    }
  } catch { /* An unavailable audio device must never affect a payment. */ }
}
document.addEventListener("click", e => {
  if (!e.isTrusted) return;
  if (pending) { pending = false; tone("open"); return; }
  const button = e.target.closest("button,a");
  if (button && !button.disabled && !button.matches("[data-mute]")) tone(button.matches("[data-tab]") ? "nav" : "click");
}, true);
window.addEventListener("pagehide", () => tone("close"));
