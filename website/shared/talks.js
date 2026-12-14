/* Public, same-origin chat. No auth secrets in URLs, localStorage, logs or messages. */
const byId = id => document.getElementById(id);
import {createRoom, entry, action, founder} from "./talks-room.js";
const founderCode = byId("founderCode");
const password = byId("talksPassword");
const username = byId("talksName");
let account = null, registering = false, pending = false;
let linkTimer;
const validUser = user => user && typeof user.username === "string" && /^[a-z0-9_]{3,24}$/.test(user.username);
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
      if (account && response.status === 401) { room.reset(); renderUser(null); room.refresh(); }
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

function founderPrompt() {
  const needed = !registering && username.value.trim().toLowerCase() === "zarazi";
  byId("founderPrompt").hidden = !needed;
  founderCode.required = needed;
  founderCode.disabled = !needed;
  if (!needed) founderCode.value = "";
}
function mode(signUp) {
  registering = signUp;
  password.value = "";
  founderPrompt();
  password.autocomplete = signUp ? "new-password" : "current-password";
  byId("authAction").textContent = signUp ? "Create account" : "Sign in";
  byId("registrationHint").hidden = !signUp;
  byId("signInMode").setAttribute("aria-pressed", String(!signUp));
  byId("registerMode").setAttribute("aria-pressed", String(signUp));
  byId("authError").textContent = "";
}

const accountPanel = byId("accountPanel"), dashboard = byId("moderation");
const adminRoute = () => location.hash === "#moderation";
function openAccount() {
  if (!accountPanel.open) accountPanel.showModal();
}
function closeRoute() {
  if (adminRoute()) history.replaceState(null, "", location.pathname + location.search);
}
function showRoute() {
  if (!adminRoute()) {
    if (dashboard.open) dashboard.close();
    byId("founderHint").hidden = true;
    return;
  }
  if (founder(account)) {
    if (accountPanel.open) accountPanel.close();
    if (!dashboard.open) dashboard.showModal();
    loadAdmin();
  } else {
    if (dashboard.open) dashboard.close();
    if (!account) {
      mode(false);
      username.value = "zarazi";
      founderPrompt();
      byId("founderHint").hidden = false;
    } else {
      byId("authError").textContent = "Only the founder can moderate Talks. Sign out to switch accounts.";
    }
    openAccount();
    if (!account) password.focus();
  }
}
byId("closeAccount").onclick = () => accountPanel.close();
byId("closeModeration").onclick = () => dashboard.close();
accountPanel.addEventListener("close", () => {
  clearCode();
  password.value = founderCode.value = "";
  byId("founderHint").hidden = true;
  byId("authError").textContent = "";
  if (!dashboard.open) closeRoute();
});
dashboard.addEventListener("close", () => {
  resetAdmin();
  if (!accountPanel.open) closeRoute();
});
window.addEventListener("hashchange", showRoute);

let adminRevision = 0, offset = 0, search = "", moderating = false;
function resetAdmin() {
  adminRevision++;
  offset = 0;
  search = "";
  byId("adminSearch").value = "";
  byId("adminUsers").replaceChildren();
  byId("adminAudit").replaceChildren();
  byId("adminCount").textContent = "";
  byId("adminError").textContent = "";
}
function renderUser(user) {
  if (user !== null && !validUser(user)) throw new Error(offline);
  const wasFounder = founder(account);
  if (account?.username !== user?.username) {
    clearCode();
    password.value = "";
    founderCode.value = "";
    resetAdmin();
  }
  account = user;
  byId("talksAuth").hidden = Boolean(user);
  byId("authFields").disabled = pending || Boolean(user);
  byId("signedIn").hidden = !user;
  byId("accountName").textContent = user ? "@" + user.username : "";
  byId("adminLink").hidden = !founder(user);
  if (wasFounder && !founder(user) && dashboard.open) showRoute();
}

async function moderate(body) {
  if (moderating || !founder(account)) throw new Error("Moderation is unavailable.");
  moderating = true;
  try {
    await request("moderate", body);
    if (dashboard.open) await loadAdmin();
  } finally {
    moderating = false;
  }
}
function memberRow(user) {
  const row = entry("div", "", "talk-member");
  const info = entry("div");
  const state = user.banned ? "Banned" : user.mutedUntil ? "Muted until " + new Date(user.mutedUntil).toLocaleString() : "";
  const posts = user.posts === 1 ? "1 post" : user.posts + " posts";
  info.append(entry("b", "@" + user.username), entry("div", [posts, state].filter(Boolean).join(" · "), "talk-caption"));
  row.append(info);
  if (founder(user)) {
    row.append(entry("span", "Founder", "talk-badge"));
  } else {
    const operations = user.banned ? ["Unban"] : [user.mutedUntil ? "Unmute" : "Mute", "Ban"];
    for (const op of operations) {
      const duration = op === "Mute" ? " for one hour" : "";
      row.append(action(op + (duration ? " · 1h" : ""), async () => {
        if (moderating || !window.confirm(op + " @" + user.username + duration + "?")) return;
        try {
          await moderate({action:op.toLowerCase(), username:user.username});
        } catch (e) { byId("adminError").textContent = e.message; }
      }));
    }
  }
  return row;
}
async function loadAdmin() {
  if (!founder(account)) return;
  const current = ++adminRevision;
  const error = byId("adminError");
  error.textContent = "";
  try {
    const data = await request("admin?search=" + encodeURIComponent(search) + "&offset=" + offset);
    if (current !== adminRevision || !founder(account)) return;
    const rows = data.users.filter(validUser).map(memberRow);
    byId("adminCount").textContent = rows.length ? (offset + 1) + "–" + (offset + rows.length) + " of " + data.total : "No matching members";
    byId("adminPrev").disabled = !offset;
    byId("adminNext").disabled = offset + rows.length >= data.total;
    byId("adminUsers").replaceChildren(...rows);
    const audit = data.audit.map(a => {
      const row = entry("li");
      row.append(entry("b", a.action + " · " + a.target), entry("div", new Date(a.createdAt).toLocaleString(), "talk-caption"));
      return row;
    });
    byId("adminAudit").replaceChildren(...(audit.length ? audit : [entry("li", "No actions yet.")]));
  } catch (e) { if (current === adminRevision) error.textContent = e.message; }
}

const room = createRoom({
  portrait: "/s/img/zarazi.webp",
  signIn: "Anyone can read Talks. Sign in to post, reply or react.",
  accountLabel: "Sign in",
  openAccount,
  load: async before => {
    const [session, data] = await Promise.all([request("session"), request("messages" + (before ? "?before=" + before : ""))]);
    return {user:session.user, data};
  },
  onSession: renderUser,
  send: payload => request(payload.emoji ? "react" : "messages", payload),
  moderate
});
byId("roomHost").append(room.root);

// Keep the newest message in view when a quote or the phone keyboard
// takes space from the conversation. Leave readers of older posts alone.
const stream = byId("messages");
let previousHeight = stream.clientHeight;
new ResizeObserver(() => {
  const height = stream.clientHeight;
  if (height < previousHeight && document.activeElement === byId("message") &&
      stream.scrollHeight - stream.scrollTop - previousHeight <= 2) {
    stream.scrollTop = stream.scrollHeight;
  }
  previousHeight = height;
}).observe(stream);

async function act(route, body) {
  if (pending) return;
  pending = true;
  const error = byId("authError");
  error.textContent = "";
  const controls = ["authFields", "createCode", "logout"].map(byId);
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
    } else {
      room.reset();
      renderUser(result.user);
      room.identify(account);
      if (!account) mode(false);
      if (adminRoute()) showRoute();
      else if (account && accountPanel.open) accountPanel.close();
      room.refresh(true);
    }
  } catch (e) { error.textContent = e.message; }
  finally {
    if (route === "login" || route === "register") password.value = founderCode.value = "";
    controls.forEach(el => el.disabled = false);
    byId("authFields").disabled = Boolean(account);
    pending = false;
  }
}

byId("adminQuery").onsubmit = event => {
  event.preventDefault();
  offset = 0;
  search = byId("adminSearch").value.trim();
  loadAdmin();
};
byId("adminPrev").onclick = () => { offset = Math.max(0, offset - 50); loadAdmin(); };
byId("adminNext").onclick = () => { offset += 50; loadAdmin(); };

byId("signInMode").onclick = () => mode(false);
byId("registerMode").onclick = () => {
  if (adminRoute()) {
    closeRoute();
    username.value = "";
    byId("founderHint").hidden = true;
  }
  mode(true);
};
username.addEventListener("input", founderPrompt);
byId("talksAuth").onsubmit = event => {
  event.preventDefault();
  founderPrompt();
  const payload = {username:username.value, password:password.value};
  if (founderCode.required) payload.founderCode = founderCode.value.trim();
  act(registering ? "register" : "login", payload);
};
byId("logout").onclick = () => { clearCode(); act("logout", {}); };
byId("createCode").onclick = () => act("code", {});
byId("hideCode").onclick = clearCode;
window.addEventListener("pagehide", () => {
  clearCode();
  password.value = founderCode.value = "";
  if (accountPanel.open) accountPanel.close();
  if (dashboard.open) dashboard.close();
  room.reset();
  renderUser(null);
});
window.addEventListener("pageshow", e => { if (e.persisted) room.refresh(true).then(showRoute); });
document.addEventListener("visibilitychange", () => { if (!document.hidden) room.refresh(); });
setInterval(() => { if (!document.hidden && !pending) room.refresh(); }, 15000);
founderPrompt();
room.refresh().then(showRoute);
