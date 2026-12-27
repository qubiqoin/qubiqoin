/* Public, same-origin chat. No auth secrets in URLs, localStorage, logs or messages. */
const byId = id => document.getElementById(id);
import {createRoom, entry, action, founder, author, blueCheck} from "./talks-room.js";
const founderCode = byId("founderCode");
const password = byId("talksPassword");
const username = byId("talksName");
let account = null, registering = false, pending = false;
let linkTimer;
// One volatile ID per page load. Never put it in storage, URLs or chat messages.
const visitId = Array.from(crypto.getRandomValues(new Uint8Array(16)),n=>n.toString(16).padStart(2,"0")).join("");
const portrait = "/s/img/zarazi.webp";
const validUser = user => user && typeof user.username === "string" && /^[a-z0-9_]{3,24}$/.test(user.username);
const offline = "Talks is unavailable. Try Refresh in a moment.";

async function request(route, body) {
  const control = new AbortController();
  const timer = setTimeout(() => control.abort(), 10000);
  try {
    const response = await fetch("/api/talks/" + route, {
      method: body ? "POST" : "GET", credentials: "same-origin", redirect: "error",
      mode: "same-origin", cache: "no-store", signal: control.signal,
      headers: {
        ...(body ? { "Content-Type": "application/json", "X-QBQ-Talks": "1" } : {}),
        ...(!document.hidden && ["session","login","register","logout"].includes(route) ? {"X-QBQ-Talks-View":visitId} : {})
      },
      body: body ? JSON.stringify(body) : undefined
    });
    if (!response.headers.get("Content-Type")?.includes("application/json")) throw new Error(offline);
    const data = await response.json();
    if (!response.ok) {
      if (account && response.status === 401) {
        room.reset();
        renderUser(null);
        room.refresh();
      }
      if (response.status === 403 && route.startsWith("admin?")) {
        resetAdmin();
        dashboard.close();
        room.refresh(true);
      }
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

let adminRevision = 0, offset = 0, search = "", moderating = false, lastRows = "";
const tabs = Array.from(dashboard.querySelectorAll("[data-admin]"));
function showAdminTab(selected) {
  for (const tab of tabs) {
    const active = selected === tab.dataset.admin;
    tab.setAttribute("aria-pressed", String(active));
    byId(tab.getAttribute("aria-controls")).hidden = !active;
  }
}
for (const tab of tabs) tab.onclick = () => showAdminTab(tab.dataset.admin);
function resetAdmin() {
  adminRevision++;
  offset = 0;
  search = "";
  lastRows = "";
  byId("adminSearch").value = "";
  byId("adminFilter").value = "all";
  showAdminTab("members");
  for (const id of ["adminStats","adminChart","adminUpdated","adminInsights","adminRange","adminActionResult"]) byId(id).replaceChildren();
  byId("adminPrev").disabled = byId("adminNext").disabled = true;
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
  const accountName = byId("accountName");
  accountName.textContent = user ? "@" + user.username : "";
  const badge = blueCheck(user);
  if (badge) accountName.append(badge);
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
const dateTime = value => new Date(value).toLocaleString(undefined, {dateStyle:"medium", timeStyle:"short"});
const shortTime = value => new Date(value).toLocaleTimeString(undefined, {hour:"2-digit", minute:"2-digit"});
const number = n => Number.isSafeInteger(n) && n>=0 ? n.toLocaleString() : "—";
const operations = {
  verify:["Grant badge", "Grant the public blue badge to"],
  unverify:["Revoke badge", "Remove the public blue badge from"],
  ban:["Ban", "Ban, sign out and remove any badge from"],
  unban:["Unban", "Lift the ban on"],
  mute:["Mute · 1h", "Silence posts and reactions for one hour for"],
  unmute:["Unmute", "Allow posts and reactions from"],
  signout:["End sessions", "Sign out all browsers and linked wallets for"],
};
function memberRow(user) {
  const row = entry("article", "", "talk-member");
  const info = entry("div", "", "talk-profile");
  const name = author(user, portrait);
  const state = user.banned ? "Banned" : user.mutedUntil ? "Muted until " + dateTime(user.mutedUntil) : "";
  const posts = user.posts === 1 ? "1 post" : number(user.posts) + " posts";
  const last = user.lastPost ? "Last post " + dateTime(user.lastPost) : user.joinedAt ? "Joined " + dateTime(user.joinedAt) : "";
  info.append(name, entry("div", [posts, state || last].filter(Boolean).join(" · "), "talk-caption"));
  row.append(info);
  if (!founder(user)) {
    const controls = entry("div","","talk-member-actions");
    const choices = user.banned ? ["unban"] : [user.verified ? "unverify" : "verify",
      user.mutedUntil ? "unmute" : "mute", "signout", "ban"];
    for (const key of choices) {
      const [label,question] = operations[key];
      const button = action(label, async () => {
        if (moderating || !founder(account) || !window.confirm(question+" @"+user.username+"?")) return;
        try {
          button.disabled = true;
          await moderate({action:key, username:user.username});
          if (dashboard.open) {
            byId("adminActionResult").textContent = label + " · @" + user.username;
            await room.refresh(true);
          }
        } catch (e) {
          if (dashboard.open) byId("adminError").textContent = e.message;
        } finally {button.disabled=false;}
      });
      button.dataset.operation = key;
      button.title = label + " · @" + user.username;
      controls.append(button);
    }
    row.append(controls);
  }
  return row;
}

function trafficChart(samples) {
  const chart = byId("adminChart");
  const peak = Math.max(1,...samples.flatMap(p=>[p.guests,p.members]));
  const svg = document.createElementNS("http://www.w3.org/2000/svg","svg");
  svg.setAttribute("viewBox","0 0 480 146");
  svg.setAttribute("aria-hidden","true");
  const table = entry("table","","talk-samples");
  const heading = entry("tr");
  for (const text of ["Interval start","Guests","Members"]) heading.append(entry("th",text));
  table.append(heading);
  samples.forEach((sample,index) => {
    const row = entry("tr");
    row.append(entry("td",shortTime(sample.start)),entry("td",number(sample.guests)),entry("td",number(sample.members)));
    table.append(row);
    for (const [key,offset] of [["guests",5],["members",20]]) {
      const rect = document.createElementNS(svg.namespaceURI,"rect");
      const n = sample[key], height = n>0 ? Math.max(3,n*127/peak) : 1;
      const title = document.createElementNS(svg.namespaceURI,"title");
      title.textContent = shortTime(sample.start) + " · " + number(n) + " " + key;
      for(const [attr,value] of Object.entries({x:index*40+offset, y:140-height, width:12, height, rx:3, class:key})) {
        rect.setAttribute(attr,String(value));
      }
      rect.append(title);
      svg.append(rect);
    }
  });
  chart.replaceChildren(svg);
  if (samples.length) {
    const details = entry("details");
    details.open = !!byId("adminRange").querySelector("details[open]");
    details.append(entry("summary","See interval counts"), table);
    byId("adminRange").replaceChildren(entry("span",shortTime(samples[0].start)+" – now · Peak scale "+peak),details);
  }
}
function overview({stats,presence}) {
  if (!stats || !presence || !Array.isArray(presence.peaks)) throw new Error("Visitor data unavailable. Refresh the page.");
  const cards = [
    ["Guest tabs",presence.guests,"Last 75 seconds"],
    ["Members online",presence.members,"Across all tabs"],
    ["Accounts",stats.members,number(stats.joined24h)+" joined in 24h"],
    ["Posts · 24h",stats.messages24h,number(stats.authors24h)+" authors"]
  ];
  byId("adminStats").replaceChildren(...cards.map(([title,value,note]) => {
    const card = entry("div");
    card.append(entry("span",title),entry("strong",number(value)),entry("small",note));
    return card;
  }));
  byId("adminInsights").replaceChildren(...[
    ["Verified members",stats.verified],["Muted",stats.muted],["Banned",stats.banned],
    ["Joined in 24h",stats.joined24h],["Authors in 24h",stats.authors24h],["Posts in 24h",stats.messages24h]
  ].flatMap(([label,total])=>[entry("dt",label),entry("dd",number(total))]));
  trafficChart(presence.peaks.slice(-12));
  byId("adminUpdated").textContent = "Updated " + shortTime(Date.now());
}
async function loadAdmin() {
  if (!dashboard.open || !founder(account)) return;
  const current = ++adminRevision;
  const error = byId("adminError");
  error.textContent = "";
  const filter = byId("adminFilter").value;
  byId("adminReload").disabled = true;
  try {
    const params = new URLSearchParams({search,offset:String(offset),status:filter});
    const data = await request("admin?" + params);
    if (current !== adminRevision || !dashboard.open || !founder(account)) return;
    if (offset && offset >= data.total) {
      offset = Math.max(0, Math.floor((data.total - 1)/50)*50);
      return loadAdmin();
    }
    overview(data);
    const users = data.users.filter(validUser);
    byId("adminCount").textContent = users.length ? (offset + 1) + "–" + (offset + users.length) + " of " + data.total : "No results";
    byId("adminPrev").disabled = !offset;
    byId("adminNext").disabled = offset + users.length >= data.total;
    const signature=JSON.stringify(users);
    if (lastRows !== signature) {
      byId("adminUsers").replaceChildren(...(users.length ? users.map(memberRow) :
        [entry("p","No matching members. Change the search or filter.","talk-caption talk-no-members")]));
      lastRows=signature;
    }
    const audit = data.audit.map(a => {
      const row = entry("li"), post = ["remove","pin","unpin"].includes(a.action);
      const label = Object.hasOwn(operations,a.action) ? operations[a.action][0] : a.action;
      row.append(entry("b",label),entry("span", (post ? "Post #" : "@") + a.target),
        entry("time",dateTime(a.createdAt),"talk-caption"));
      return row;
    });
    byId("adminAudit").replaceChildren(...(audit.length ? audit : [entry("li", "No actions yet.")]));
  } catch (e) {
    if (current === adminRevision) {
      error.textContent = e.message;
      byId("adminUsers").replaceChildren();
      lastRows="";
    }
  } finally {
    if (current===adminRevision) byId("adminReload").disabled = false;
  }
}

const room = createRoom({
  portrait,
  signIn: "Sign in to post, reply or react.",
  resources: byId("talksHelp"),
  accountLabel: "Sign in",
  openAccount,
  load: async before => {
    const [session, data] = await Promise.all([request("session"), request("messages" + (before ? "?before=" + before : ""))]);
    return {user:session.user, roster:session.roster, data};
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

byId("adminReload").onclick = () => loadAdmin();
byId("adminFilter").onchange = () => byId("adminQuery").requestSubmit();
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
function refreshVisible() {
  if (document.hidden || pending) return;
  room.refresh();
  if (dashboard.open && !moderating && !byId("adminReload").disabled) loadAdmin();
}
document.addEventListener("visibilitychange", refreshVisible);
setInterval(refreshVisible, 15000);
founderPrompt();
room.refresh().then(showRoute);
