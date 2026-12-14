// UTC arithmetic avoids DST shifts. This timeline is independent of all signing paths.
const start = document.getElementById("listedAt");
start.value = new Date().toISOString().slice(0, 16);
function timeline() {
  const at = start.valueAsNumber;
  for (const stamp of document.querySelectorAll("time[data-duration]")) {
    if (!Number.isFinite(at) || !start.validity.valid) {
      stamp.textContent = "Choose a valid listing time";
      stamp.removeAttribute("datetime");
      continue;
    }
    const hours = Number(stamp.dataset.duration);
    stamp.dateTime = new Date(at + hours * 3600000).toISOString();
    const delta = stamp.dataset.phase || (hours === 18 ? "Hour 18" : "Day " + hours / 24);
    stamp.textContent = delta + " · " + stamp.dateTime.slice(0, 16).replace("T", " ") + " UTC";
  }
}
start.addEventListener("input", timeline);
timeline();
