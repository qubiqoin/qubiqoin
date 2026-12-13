/* Public, same-origin chat. No auth secrets in URLs, localStorage, logs or messages. */
const byId = id => document.getElementById(id);
const feed = byId("messages");
const password = byId("talksPassword");
const username = byId("talksName");
let account = null, registering = false, lastBatch = "", pending = false;
let linkTimer, refreshing = false, refreshAgain = false;
const validUser = user => user && typeof user.username === "string" && /^[a-z0-9_]{3,24}$/.test(user.username);
const founder = user => user.founder === true && user.username === "zarazi";
const offline = "Talks is unavailable. Try Refresh in a moment.";

async function request(route, body) {
  const control = new AbortController();
  const timer = setTimeout(() => control.abort(), 10000);
  try {
    const response = await fetch("/api/talks/" + route, {
      method: body ? "POST" : "GET", credentials: "same-origin", redirect: "error",
      mode: "same-origin", cache: "no-store", signal: control.signal,
      headers: body ? { "Content-Type": "application/json", "X-QBQ-Talks": "1" } : {},
      body: body ? JSON.stringify(body) : undefined
    });
    if (!response.headers.get("Content-Type")?.includes("application/json")) throw new Error(offline);
    const data = await response.json();
    if (!response.ok) {
      if (account && response.status === 401) renderUser(null);
      throw new Error(typeof data.error === "string" ? data.error.slice(0, 200) : offline);
    }
    return data;
  } catch (error) {
    if (error.name !== "Error") throw new Error(offline);
    throw error;
  } finally { clearTimeout(timer); }
}

function clearCode() {
  clearInterval(linkTimer);
  byId("linkInfo").hidden = true;
  byId("linkCode").textContent = "";
}

function renderUser(user) {
  if (user !== null && !validUser(user)) throw new Error(offline);
  if (account?.username !== user?.username) {
    clearCode();
    byId("message").value = "";
    password.value = "";
  }
  account = user;
  byId("talksAuth").hidden = Boolean(user);
  byId("authFields").disabled = Boolean(user);
  byId("signedIn").hidden = !user;
  byId("accountName").textContent = user ? "@" + user.username : "";
  byId("composer").hidden = !user;
}

function entry(tag, text, style) {
  const el = document.createElement(tag);
  if (style) el.className = style;
  el.textContent = text;
  return el;
}

function renderPosts(messages) {
  if (!Array.isArray(messages)) throw new Error(offline);
  const batch = messages.slice(-50).filter(m => validUser(m) && typeof m.text === "string" &&
    Number.isFinite(Date.parse(m.createdAt)));
  const signature = JSON.stringify(batch);
  if (lastBatch === signature) return;
  const nearEnd = !lastBatch || feed.scrollHeight - feed.scrollTop - feed.clientHeight < 80;
  lastBatch = signature;
  const rows = batch.map(post => {
    const row = entry("li", "");
    const author = entry("div", "", "post-author");
    if (founder(post)) {
      const frame = entry("span", "", "portrait");
      const image = document.createElement("img");
      image.src = "/s/img/zarazi.webp";
      image.alt = "";
      frame.append(image);
      author.append(frame, entry("b", "Zarazi Sokani"), entry("span", "Founder", "pill ok"));
    } else {
      author.append(entry("b", "@" + post.username));
    }
    const date = new Date(post.createdAt);
    const stamp = entry("time", date.toLocaleString(undefined, {dateStyle:"medium", timeStyle:"short"}), "t-caption");
    stamp.dateTime = date.toISOString();
    author.append(stamp);
    const body = entry("p", post.text.slice(0, 2000));
    body.dir = "auto";
    row.append(author, body);
    return row;
  });
  feed.replaceChildren(...(rows.length ? rows : [entry("li", "No recent messages. Start the conversation.", "empty-message")]));
  if (nearEnd) feed.scrollTop = feed.scrollHeight;
}

let revision = 0;
async function refresh() {
  if (refreshing) { refreshAgain = true; return; }
  refreshing = true;
  byId("refreshRoom").disabled = true;
  const current = revision;
  try {
    const [session, data] = await Promise.all([request("session"), request("messages")]);
    if (revision === current && !pending) renderUser(session.user);
    renderPosts(data.messages);
    byId("roomState").textContent = "Latest 50 posts · Updated " + new Date().toLocaleTimeString();
  } catch {
    byId("roomState").textContent = (lastBatch ? "Showing earlier posts. " : "") + offline;
  } finally {
    refreshing = false;
    byId("refreshRoom").disabled = false;
    if (refreshAgain) { refreshAgain = false; refresh(); }
  }
}

function mode(signUp) {
  registering = signUp;
  password.value = "";
  password.autocomplete = signUp ? "new-password" : "current-password";
  byId("authAction").textContent = signUp ? "Create account" : "Sign in";
  byId("registrationHint").hidden = !signUp;
  byId("signInMode").setAttribute("aria-pressed", String(!signUp));
  byId("registerMode").setAttribute("aria-pressed", String(signUp));
  byId("authError").textContent = "";
}

async function act(route, body) {
  if (pending) return;
  pending = true;
  revision++;
  const error = byId(route === "messages" ? "roomError" : "authError");
  error.textContent = "";
  const controls = ["authFields", "createCode", "logout", "message", "post"].map(byId);
  controls.forEach(el => el.disabled = true);
  try {
    const result = await request(route, body);
    if (route === "code") {
      clearCode();
      const end = Date.now() + result.expiresIn * 1000;
      byId("linkCode").textContent = result.code;
      byId("linkInfo").hidden = false;
      const tick = () => {
        const left = Math.ceil((end - Date.now()) / 1000);
        if (left <= 0) clearCode();
        else byId("linkExpiry").textContent = "Single use · Expires in " + left + " seconds";
      };
      linkTimer = setInterval(tick, 1000);
      tick();
    } else if (route === "messages") {
      byId("message").value = "";
      refresh();
    } else {
      renderUser(result.user);
      if (!account) mode(false);
      refresh();
    }
  } catch (e) { error.textContent = e.message; }
  finally {
    if (route === "login" || route === "register") password.value = "";
    controls.forEach(el => el.disabled = false);
    byId("authFields").disabled = Boolean(account);
    pending = false;
    revision++;
  }
}

byId("signInMode").onclick = () => mode(false);
byId("registerMode").onclick = () => mode(true);
byId("talksAuth").onsubmit = event => {
  event.preventDefault();
  act(registering ? "register" : "login", { username: username.value, password: password.value });
};
byId("post").onclick = () => act("messages", {text: byId("message").value.trim()});
byId("logout").onclick = () => { clearCode(); act("logout", {}); };
byId("createCode").onclick = () => act("code", {});
byId("hideCode").onclick = clearCode;
byId("refreshRoom").onclick = refresh;
window.addEventListener("pagehide", () => { clearCode(); password.value = ""; });
document.addEventListener("visibilitychange", () => { if (!document.hidden) refresh(); });
setInterval(() => { if (!document.hidden && !refreshing && !pending) refresh(); }, 15000);
refresh();
