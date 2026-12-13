/* The website and desktop wallet share the same public, text-only chat view.
   Callers supply a transport. This module never handles credentials or keys. */
const emoji = ["\u{1f44d}", "\u2764\ufe0f", "\u{1f525}", "\u{1f389}", "\u{1f440}"];
const validUser = u => u && typeof u.username === "string" && /^[a-z0-9_]{3,24}$/.test(u.username);
export const founder = u => u?.username === "zarazi" && u.founder === true;
export function entry(tag, text = "", style = "") {
  const el = document.createElement(tag);
  if (style) el.className = style;
  el.textContent = text;
  return el;
}
export function action(label, click, style = "talk-button") {
  const el = entry("button", label, style);
  el.type = "button";
  el.addEventListener("click", click);
  return el;
}
function named(tag, id, style) {
  const el = entry(tag, "", style);
  el.id = id;
  return el;
}
function author(user, portrait) {
  const el = entry("div", "", "talk-name");
  const mark = entry("span", user.username.slice(0, 2).toUpperCase(), "talk-avatar");
  mark.setAttribute("aria-hidden", "true");
  if (founder(user)) {
    const image = document.createElement("img");
    image.src = portrait;
    image.alt = "";
    mark.replaceChildren(image);
  }
  el.append(mark, entry("b", "@" + user.username));
  if (founder(user)) el.append(entry("span", "Founder", "talk-badge"));
  return el;
}
const excerpt = m => "@" + m.username + "  " + m.text.slice(0, 90).replace(/\s+/g, " ");

export function createRoom({portrait, load, send, moderate, signIn, onSession, openAccount, accountLabel}) {
  let viewer = null, last = "", replyTo = null, nextBefore = null;
  let revision = 0, pending = false, loading = false;
  const history = new Map();
  const limit = 300;
  let latestCursor = null, browsing = false;
  const root = entry("section", "", "talk-room");
  root.setAttribute("aria-labelledby", "room-title");
  const main = entry("div", "", "talk-main");
  const members = entry("details", "", "talk-members");
  const count = entry("summary", "Members", "talk-button"), list = entry("div");
  members.append(count, list);
  members.addEventListener("keydown", e => {
    if (e.key === "Escape") { members.open = false; count.focus(); }
  });
  members.addEventListener("focusout", e => {
    if (!members.contains(e.relatedTarget)) members.open = false;
  });
  const head = entry("div", "", "talk-head");
  const title = named("h2", "room-title");
  title.textContent = "Talks";
  const about = entry("div", "", "talk-heading");
  const status = named("div", "roomState", "talk-caption");
  status.setAttribute("role", "status");
  status.textContent = "Loading messages…";
  about.append(title, status);
  const reload = action("↻", () => refresh());
  reload.id = "refreshRoom";
  reload.setAttribute("aria-label", "Refresh");
  reload.title = "Refresh";
  const account = action(accountLabel, openAccount, "talk-button talk-primary");
  account.id = "talkAccount";
  account.setAttribute("aria-haspopup", "dialog");
  const admin = action("Moderation", () => { location.hash = "moderation"; });
  admin.hidden = true;
  admin.id = "openModeration";
  const findBar = entry("div", "", "talk-find");
  findBar.hidden = true;
  const query = named("input", "talkSearch");
  query.type = "search";
  query.placeholder = "Find a message or @member in loaded posts";
  query.setAttribute("aria-label", query.placeholder);
  query.maxLength = 120;
  const matches = entry("span", "", "talk-caption");
  const find = action("Find", () => {
    findBar.hidden = !findBar.hidden;
    find.setAttribute("aria-expanded", String(!findBar.hidden));
    query.value = "";
    filter();
    (findBar.hidden ? find : query).focus();
  });
  find.setAttribute("aria-expanded", "false");
  query.oninput = () => filter();
  query.onkeydown = e => { if (e.key === "Escape") find.click(); };
  findBar.append(query, matches, action("Clear", () => { query.value = ""; filter(); query.focus(); }));
  head.append(about, reload, find, members, admin, account);
  const pin = entry("div", "", "talk-pin");
  pin.hidden = true;
  const older = action("Load earlier messages", () => refresh(false, nextBefore));
  older.hidden = true;
  const latest = action("Back to latest", () => {
    history.clear();
    browsing = false;
    last = "";
    refresh(true);
  });
  latest.hidden = true;
  const feed = named("ol", "messages", "talk-feed");
  feed.setAttribute("aria-label", "Public conversation");
  feed.tabIndex = 0;
  const error = named("div", "roomError", "talk-error");
  error.setAttribute("role", "alert");
  const composer = named("form", "composer", "talk-compose");
  const input = named("textarea", "message");
  input.maxLength = 1000;
  input.autocomplete = "off";
  input.spellcheck = false;
  input.rows = 1;
  input.placeholder = "Write a public message…";
  input.setAttribute("aria-label", "Public message");
  const quote = entry("div", "", "talk-quote");
  const hint = entry("div", "", "talk-read");
  hint.append(entry("span", signIn), action(accountLabel, openAccount, "talk-button talk-primary"));
  const footer = entry("div", "", "talk-footer");
  const post = named("button", "post", "btn btn-primary");
  post.textContent = "Post";
  post.type = "submit";
  footer.append(input, post);
  composer.append(quote, footer, entry("div", "Public · 1,000 characters · No links or private information", "talk-caption"));
  main.append(head, findBar, pin, feed, latest, hint, composer, error);
  root.append(main);

  function filter() {
    const key = query.value.trim().toLowerCase();
    let n = 0;
    for (const row of feed.querySelectorAll(".talk-row")) {
      const msg = history.get(Number(row.dataset.id));
      row.hidden = !!key && !("@" + msg.username + " " + msg.text).toLowerCase().includes(key);
      if (!row.hidden) n++;
    }
    matches.textContent = key ? n + " found" : "";
  }

  function access() {
    composer.hidden = !viewer;
    hint.hidden = !!viewer;
    post.disabled = input.disabled = pending;
    reload.disabled = older.disabled = pending || loading;
    admin.hidden = !moderate || !founder(viewer);
    account.textContent = viewer ? "@" + viewer.username : accountLabel;
    account.title = viewer ? "Talks account · @" + viewer.username : accountLabel;
  }

  function reply(message) {
    replyTo = message;
    quote.hidden = !message;
    quote.replaceChildren();
    if (message) quote.append(entry("span", "Replying to " + excerpt(message)), action("Cancel", () => reply(null)));
  }

  function identify(user) {
    const next = validUser(user) ? user : null;
    if (viewer?.username !== next?.username || founder(viewer) !== founder(next)) {
      viewer = next;
      history.clear();
      nextBefore = null;
      latestCursor = null;
      browsing = false;
      latest.hidden = true;
      if (!findBar.hidden) find.click();
      input.value = "";
      reply(null);
      last = "";
      // Remove stale controls immediately on logout or account changes.
      feed.replaceChildren();
      error.textContent = "";
    }
    access();
  }

  async function submit(payload, moderation = false) {
    if (pending || !viewer) return;
    const current = ++revision;
    pending = true;
    loading = false;
    error.textContent = "";
    access();
    let changed = null;
    try {
      if (moderation) await moderate(payload);
      else await send(payload);
      if (current !== revision) return;
      changed = payload.id;
      if (payload.text) {
        browsing = false;
        history.clear();
        last = "";
        if (!findBar.hidden) find.click();
        input.value = "";
        reply(null);
      }
    } catch (e) {
      if (current === revision) error.textContent = e.message;
    } finally {
      if (current === revision) {
        pending = false;
        access();
        if (payload.text) input.focus();
        await refresh(true, null, changed);
      }
    }
  }

  composer.addEventListener("submit", e => {
    e.preventDefault();
    const text = input.value.trim();
    if (text && !composer.hidden) submit(replyTo ? {text, replyTo:replyTo.id} : {text});
  });
  input.addEventListener("keydown", e => {
    if (e.key === "Enter" && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      post.click();
    }
  });

  function renderRow(message) {
    const row = entry("li", "", "talk-row");
    row.dataset.id = message.id;
    row.classList.toggle("talk-mine", message.username === viewer?.username);
    const header = author(message, portrait);
    header.classList.add("post-author");
    const date = new Date(message.createdAt);
    const stamp = entry("time", date.toLocaleString(undefined, {dateStyle:"medium", timeStyle:"short"}), "talk-caption");
    stamp.dateTime = date.toISOString();
    header.append(stamp);
    if (message.pinned) header.append(entry("span", "Pinned", "talk-badge"));
    row.append(header);
    if (message.replyTo) {
      const original = history.get(message.replyTo);
      row.append(entry("div", original ? excerpt(original) : "Earlier message unavailable", "talk-excerpt"));
    }
    const body = entry("p", message.text.slice(0, 1000));
    body.dir = "auto";
    row.append(body);
    const tools = entry("div", "", "talk-actions");
    if (Number.isSafeInteger(message.id)) {
      const id = message.id;
      if (!composer.hidden) {
        tools.append(action("Reply", () => {
          reply(message);
          input.focus();
        }));
      }
      for (const symbol of emoji) {
        const n = message.reactions?.[symbol];
        const display = Number.isSafeInteger(n) && n > 0 ? " " + n : "";
        if (viewer) {
          const b = action(symbol + display, () => submit({id, emoji:symbol}));
          b.title = "Toggle " + symbol + " reaction";
          if (display) b.classList.add("talk-reacted");
          tools.append(b);
        } else if (display) tools.append(entry("span", symbol + display, "talk-caption"));
      }
      if (founder(viewer) && moderate) {
        for (const op of [message.pinned ? "Unpin" : "Pin", "Remove"]) {
          tools.append(action(op, () => {
            if (window.confirm(op + " this message from @" + message.username + "?")) {
              submit({action:op.toLowerCase(), id}, true);
            }
          }));
        }
      }
    }
    if (tools.childElementCount) row.append(tools);
    return row;
  }

  function render(data, before) {
    if (!Array.isArray(data.messages)) throw new Error("Messages could not be loaded.");
    const valid = m => validUser(m) && typeof m.text === "string" &&
      Number.isSafeInteger(m.id) && Number.isFinite(Date.parse(m.createdAt));
    const page = data.messages.filter(valid);
    const pinned = valid(data.pinned) ? data.pinned : null;
    const people = (Array.isArray(data.members) ? data.members : []).filter(validUser).slice(0, 100);
    const online = Number.isSafeInteger(data.online) ? data.online + " active in 5m" : "Public chat";
    status.textContent = online + " · " + new Date().toLocaleTimeString([], {hour:"2-digit", minute:"2-digit"});
    // Reconcile the refreshed page, including any removals, while keeping
    // the older pages the reader has explicitly loaded.
    const cursor = Number.isSafeInteger(data.nextBefore) && data.nextBefore > 0 ? data.nextBefore : null;
    const firstPage = !last;
    if (!before) latestCursor = cursor;
    if (!before && !browsing) {
      for (const [id, msg] of history) {
        if (!cursor || id >= cursor || (msg.pinned && id !== pinned?.id)) history.delete(id);
      }
    }
    if (firstPage || before || !cursor) nextBefore = cursor;
    if (before || !browsing) for (const message of page) history.set(message.id, message);
    if (pinned) history.set(pinned.id, pinned);
    const batch = Array.from(history.values()).sort((a,b) => a.id - b.id);
    if (batch.length > limit) {
      if (before) {
        browsing = true;
        for (const item of batch.splice(limit)) history.delete(item.id);
      } else {
        for (const item of batch.splice(0, batch.length - limit)) history.delete(item.id);
        nextBefore = batch[0].id;
      }
    }
    latest.hidden = !browsing;
    const signature = JSON.stringify([batch, people, nextBefore, pinned]);
    if (last === signature) return;
    const nearEnd = firstPage || feed.scrollHeight - feed.scrollTop - feed.clientHeight < 80;
    const oldTop = feed.scrollTop, oldHeight = feed.scrollHeight;
    pin.hidden = !pinned;
    pin.textContent = pinned ? "Pinned · " + excerpt(pinned) : "";
    const rows = batch.map(renderRow);
    if (!rows.length) {
      const empty = entry("li", "", "talk-empty");
      empty.append(entry("strong", "Welcome to Talks"), entry("span", "Start the public conversation."));
      rows.push(empty);
    }
    older.hidden = !nextBefore;
    if (nextBefore) {
      const more = entry("li", "", "talk-earlier");
      more.append(older);
      rows.unshift(more);
    }
    feed.replaceChildren(...rows);
    filter();
    feed.scrollTop = before ? oldTop + feed.scrollHeight - oldHeight : nearEnd ? feed.scrollHeight : oldTop;
    count.textContent = "Members · " + people.length;
    list.replaceChildren(...people.map(p => author(p, portrait)));
    if (!people.length) list.append(entry("div", "No recent members", "talk-caption"));
    last = signature;
  }

  async function refresh(force = false, before = null, changed = null) {
    if (pending || (loading && !force)) return;
    loading = true;
    reload.disabled = older.disabled = true;
    const current = ++revision;
    try {
      const result = await load(before);
      if (revision !== current || !result) return;
      // A reaction or moderation action can target a post outside the latest page.
      if (changed && (browsing || changed < latestCursor || changed < result.data.nextBefore)) {
        const update = await load(changed + 1);
        if (revision !== current || !update) return;
        const currentPost = update.data.messages.find(m => m.id === changed);
        if (currentPost) history.set(changed, currentPost);
        else history.delete(changed);
      }
      identify(result.user);
      onSession(result.user);
      render(result.data, before);
    } catch (e) {
      if (revision === current) status.textContent = (last ? "Showing earlier posts. " : "") + e.message;
    } finally {
      if (revision === current) {
        loading = false;
        reload.disabled = older.disabled = false;
      }
    }
  }

  function reset() {
    revision++;
    last = "";
    pending = loading = reload.disabled = older.disabled = false;
    history.clear();
    nextBefore = null;
    latestCursor = null;
    browsing = false;
    latest.hidden = true;
    if (!findBar.hidden) find.click();
    pin.hidden = true;
    pin.textContent = "";
    members.open = false;
    identify(null);
    feed.replaceChildren();
    count.textContent = "Members";
    list.replaceChildren();
    error.textContent = "";
    status.textContent = "Loading messages…";
  }
  reply(null);
  access();
  return {root, refresh, reset, identify};
}
