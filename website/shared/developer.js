import { config, get, resume } from "./api.js";

const select = document.getElementById("endpoint");
const result = document.getElementById("result");
const state = document.getElementById("queryState");
const submit = document.getElementById("runQuery");
const allowed = new Set(Array.from(select.options, option => option.value));
function command() {
  const endpoint = new URL(config.api + select.value, location.href);
  return "curl --fail --silent --show-error '" + endpoint.href + "'";
}
document.getElementById("copyRequest").addEventListener("click", async () => {
  if (!allowed.has(select.value)) return;
  const request = command();
  try {
    await navigator.clipboard.writeText(request);
    state.textContent = "Copied the curl command.";
  } catch { state.textContent = request; }
});
async function run() {
  const path = select.value;
  if (!allowed.has(path) || submit.disabled) return;
  submit.disabled = select.disabled = true;
  state.textContent = "Requesting " + path;
  result.textContent = "";
  resume();
  const response = await get(path, {maxAge: 0});
  if (response.state === "ok") {
    result.textContent = JSON.stringify(response.data, null, 2);
    state.textContent = "GET " + path + " · " + new Date().toLocaleTimeString();
  } else {
    result.textContent = "No response to display. Check the network and try again.";
    state.textContent = "GET " + path + " · " + response.state;
  }
  submit.disabled = select.disabled = false;
}
document.getElementById("playground").addEventListener("submit", event => { event.preventDefault(); run(); });
select.addEventListener("change", () => {
  state.textContent = "Select Run to refresh the response.";
  result.textContent = command();
});
run();
