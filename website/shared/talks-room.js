/* The website and desktop wallet share the same public, text-only chat view.
   Callers supply a transport. This module never handles credentials or keys. */
const channels = {
  general: "Meet the QUBIQOIN community",
  announcements: "Project updates from the founder",
  exchange: "Discuss QBQ and Bitcoin swaps",
  mining: "Compare mining setups and performance",
  developers: "Build on the network",
  help: "Ask for help without sharing secrets"
};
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

export function createRoom({portrait, load, send, moderate, signIn, onSession}) {
  let channel = "general", viewer = null, last = "", replyTo = null;
  let revision = 0, pending = false, loading = false;
  const drafts = new Map();
  const root = entry("section", "", "talk-room");
  root.setAttribute("aria-labelledby", "room-title");
  const frame = entry("div", "", "talk-frame");
  const rail = entry("div", "", "talk-rail");
  const nav = entry("div", "", "talk-channels");
  nav.setAttribute("role", "group");
  nav.setAttribute("aria-label", "Public channels");
  const main = entry("div", "", "talk-main");
  const members = entry("details", "", "talk-members");
  const count = entry("summary", "Members"), list = entry("div");
  members.append(count, list);
  const head = entry("div", "", "talk-head");
  const title = named("h2", "room-title"), topic = entry("div", "", "talk-caption");
  const about = entry("div");
  about.append(title, topic);
  const reload = action("Refresh", () => refresh());
  reload.id = "refreshRoom";
  head.append(about, reload);
  const status = named("div", "roomState", "talk-caption");
  status.setAttribute("role", "status");
  const feed = named("ol", "messages", "talk-feed");
  feed.setAttribute("aria-label", "Recent public messages");
  feed.tabIndex = 0;
  const error = named("div", "roomError", "talk-error");
  error.setAttribute("role", "alert");
  const composer = named("form", "composer", "talk-compose");
  const input = named("textarea", "message");
  input.maxLength = 1000;
  input.autocomplete = "off";
  input.spellcheck = false;
  input.rows = 2;
  input.setAttribute("aria-label", "Public message");
  const quote = entry("div", "", "talk-quote");
  const hint = entry("div", "", "talk-read");
  const footer = entry("div", "", "talk-footer");
  const post = named("button", "post", "btn btn-primary");
  post.textContent = "Post";
  post.type = "submit";
  footer.append(entry("span", "Public · 1,000 characters · No links", "talk-caption"), post);
  composer.append(quote, input, footer);
  main.append(head, status, feed, hint, composer, error);
  rail.append(entry("div", "Channels", "talk-kicker"), nav, members);
  frame.append(rail, main);
  root.append(frame);

  function access() {
    const readOnly = channel === "announcements" && !founder(viewer);
    composer.hidden = !viewer || readOnly;
    hint.hidden = !composer.hidden;
    hint.textContent = readOnly ? "Only the founder can post announcements." : signIn;
    post.disabled = input.disabled = pending;
    reload.disabled = pending || loading;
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
      drafts.clear();
      input.value = "";
      reply(null);
      last = "";
      // Remove stale controls immediately on logout or account changes.
      feed.replaceChildren();
      error.textContent = "";
    }
    access();
  }

  function select(name) {
    if (name === channel && title.textContent) return;
    if (viewer) drafts.set(channel, {text: input.value, replyTo});
    channel = name;
    title.textContent = "# " + name;
    topic.textContent = channels[name];
    input.placeholder = "Message #" + name;
    input.value = drafts.get(name)?.text || "";
    reply(drafts.get(name)?.replyTo || null);
    for (const b of nav.children) b.setAttribute("aria-pressed", String(b.dataset.name === name));
    feed.replaceChildren();
    last = "";
    error.textContent = "";
    status.textContent = "Loading messages…";
    access();
  }
  for (const name of Object.keys(channels)) {
    const button = action("# " + name, () => {
      if (channel !== name && !pending) {
        select(name);
        refresh(true);
      }
    }, "talk-channel");
    button.dataset.name = name;
    nav.append(button);
  }

  async function submit(payload, moderation = false) {
    if (pending || !viewer) return;
    const current = ++revision;
    pending = true;
    error.textContent = "";
    access();
    for (const b of nav.children) b.disabled = true;
    try {
      if (moderation) await moderate(payload);
      else await send(payload);
      if (current !== revision) return;
      if (payload.text) {
        input.value = "";
        reply(null);
        drafts.delete(channel);
      }
    } catch (e) {
      if (current === revision) error.textContent = e.message;
    } finally {
      if (current === revision) {
        pending = false;
        for (const b of nav.children) b.disabled = false;
        access();
        if (payload.text) input.focus();
        await refresh(true);
      }
    }
  }

  composer.addEventListener("submit", e => {
    e.preventDefault();
    const text = input.value.trim();
    if (text && !composer.hidden) submit({text, channel, replyTo:replyTo?.id ?? null});
  });
  input.addEventListener("keydown", e => {
    if (e.key === "Enter" && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      post.click();
    }
  });

  function renderRow(message, batch) {
    const row = entry("li", "", "talk-row");
    const header = author(message, portrait);
    header.classList.add("post-author");
    const date = new Date(message.createdAt);
    const stamp = entry("time", date.toLocaleString(undefined, {dateStyle:"medium", timeStyle:"short"}), "talk-caption");
    stamp.dateTime = date.toISOString();
    header.append(stamp);
    if (message.pinned) header.append(entry("span", "Pinned", "talk-badge"));
    row.append(header);
    if (message.replyTo) {
      const original = batch.find(m => m.id === message.replyTo);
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

  function render(data) {
    if (!Array.isArray(data.messages)) throw new Error("Messages could not be loaded.");
    const batch = data.messages.slice(-100).filter(m => validUser(m) && typeof m.text === "string" &&
      Number.isFinite(Date.parse(m.createdAt)) && (!m.channel || m.channel === channel));
    const people = (Array.isArray(data.members) ? data.members : []).filter(validUser).slice(0, 100);
    const online = Number.isSafeInteger(data.online) ? data.online + " active · 5m · " : "";
    status.textContent = online + "Updated " + new Date().toLocaleTimeString();
    const signature = JSON.stringify([batch, people]);
    if (last === signature) return;
    const nearEnd = !last || feed.scrollHeight - feed.scrollTop - feed.clientHeight < 80;
    const oldTop = feed.scrollTop;
    const rows = batch.map(m => renderRow(m, batch));
    if (!rows.length) {
      const empty = entry("li", "", "talk-empty");
      empty.append(entry("strong", "Welcome to #" + channel), entry("span", "No recent messages in this channel."));
      rows.push(empty);
    }
    feed.replaceChildren(...rows);
    feed.scrollTop = nearEnd ? feed.scrollHeight : oldTop;
    count.textContent = "Members · " + people.length;
    list.replaceChildren(...people.map(p => author(p, portrait)));
    if (!people.length) list.append(entry("div", "No recent members", "talk-caption"));
    last = signature;
  }

  async function refresh(force = false) {
    if (pending || (loading && !force)) return;
    loading = true;
    reload.disabled = true;
    const current = ++revision;
    try {
      const result = await load(channel);
      if (revision !== current || !result) return;
      identify(result.user);
      onSession(result.user);
      render(result.data);
    } catch (e) {
      if (revision === current) status.textContent = (last ? "Showing earlier posts. " : "") + e.message;
    } finally {
      if (revision === current) {
        loading = false;
        reload.disabled = false;
      }
    }
  }

  function reset() {
    revision++;
    last = "";
    pending = loading = reload.disabled = false;
    for (const b of nav.children) b.disabled = false;
    identify(null);
    feed.replaceChildren();
    count.textContent = "Members";
    list.replaceChildren();
    error.textContent = "";
    status.textContent = "Loading messages…";
  }
  select(channel);
  return {root, refresh, reset, identify};
}
