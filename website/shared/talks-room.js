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
export function blueCheck(user) {
  if (!validUser(user) || (!founder(user) && user.verified !== true)) return null;
  const badge = entry("span", "", "talk-verified");
  badge.setAttribute("role", "img");
  badge.setAttribute("aria-label", "Verified Talks account");
  badge.title = "Verified Talks account";
  const icon = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  icon.setAttribute("viewBox", "0 0 24 24");
  icon.setAttribute("aria-hidden", "true");
  const seal = document.createElementNS(icon.namespaceURI,"path");
  seal.setAttribute("d","M12 1 15 3.2 18.8 3.1 20 6.7 23 9 21.8 12.5 22.8 16 19.7 18 18.2 21.5 14.6 21.1 12 23 9.4 21.1 5.8 21.5 4.3 18 1.2 16 2.2 12.5 1 9 4 6.7 5.2 3.1 9 3.2Z");
  const check = document.createElementNS(icon.namespaceURI,"path");
  check.setAttribute("d", "m7.5 12 3 3 6-6");
  icon.append(seal,check);
  badge.append(icon);
  return badge;
}
export function author(user, portrait, mention) {
  const el = entry("div", "", "talk-name");
  const mark = entry("span", user.username.slice(0, 2).toUpperCase(), "talk-avatar");
  mark.setAttribute("aria-hidden", "true");
  mark.dataset.tone = String([...user.username].reduce((sum,c) => sum + c.charCodeAt(0), 0) % 4);
  if (founder(user)) {
    const image = document.createElement("img");
    image.src = portrait;
    image.alt = "";
    mark.replaceChildren(image);
  }
  const name = entry("b", "@" + user.username);
  if (mention) {
    const link = action("", () => mention(user.username), "talk-author-link");
    link.title = "Mention @" + user.username;
    link.append(mark, name);
    el.append(link);
  } else el.append(mark, name);
  const verified = blueCheck(user);
  if (verified) el.append(verified);
  if (founder(user)) el.append(entry("span", "Founder", "talk-badge"));
  return el;
}
const excerpt = m => "@" + m.username + "  " + m.text.slice(0, 90).replace(/\s+/g, " ");

// Static line icons keep the conversation neutral until someone reacts.
function tool(label, path, click, text = "") {
  const button = action(text, click, "talk-button talk-tool");
  button.title = label;
  button.setAttribute("aria-label", label);
  const icon = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  icon.setAttribute("viewBox", "0 0 24 24");
  icon.setAttribute("aria-hidden", "true");
  const shape = document.createElementNS(icon.namespaceURI, "path");
  shape.setAttribute("d", path);
  icon.append(shape);
  button.prepend(icon);
  return button;
}

function messageBody(message, viewer) {
  const body = entry("p");
  body.dir = "auto";
  const text = Array.from(message.text).slice(0, 1000).join("");
  // Plain text on the wire. Do not interpret HTML, email addresses or parts
  // of longer names as mentions, and never turn a user's text into a URL.
  const handles = /(^|[^\p{L}\p{N}_@])@([A-Za-z0-9_]{3,24})(?![\p{L}\p{N}_])/gu;
  let start = 0;
  for (const match of text.matchAll(handles)) {
    const handle = match[2].toLowerCase();
    if (handle === "everyone" || handle === "here") continue;
    body.append(text.slice(start, match.index + match[1].length));
    const tag = entry("bdi", "@" + match[2], "talk-mention");
    tag.classList.toggle("talk-mention-self", handle === viewer?.username);
    body.append(tag);
    start = match.index + match[0].length;
  }
  body.append(text.slice(start));
  return body;
}

export function createRoom({portrait, load, send, moderate, signIn, onSession, openAccount, accountLabel}) {
  let viewer = null, last = "", replyTo = null, nextBefore = null;
  let revision = 0, pending = false, loading = false;
  let handles = [], activeOption = 0, picker = null, suggestionToken = null;
  let missingReply = false;
  const history = new Map();
  const limit = 300;
  let latestCursor = null, browsing = false, badgeRevision = null;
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
  const reload = tool("Refresh", "M20 6v5h-5M4 18v-5h5M20 11a8 8 0 0 0-14-4M4 13a8 8 0 0 0 14 4", () => refresh());
  const theme = tool("Switch theme", "M20 14a8.5 8.5 0 0 1-10-10A9 9 0 1 0 20 14Z", () => window.qbqToggleTheme?.());
  theme.id = "talkTheme";
  reload.id = "refreshRoom";
  reload.setAttribute("aria-label", "Refresh");
  reload.title = "Refresh";
  const account = action(accountLabel, openAccount, "talk-button talk-primary");
  account.id = "talkAccount";
  account.setAttribute("aria-haspopup", "dialog");
  const admin = action("Admin", () => { location.hash = "moderation"; });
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
    closePicker();
    findBar.hidden = !findBar.hidden;
    find.setAttribute("aria-expanded", String(!findBar.hidden));
    query.value = "";
    filter();
    (findBar.hidden ? find : query).focus();
  });
  find.setAttribute("aria-expanded", "false");
  query.oninput = () => { closePicker(); filter(); };
  query.onkeydown = e => { if (e.key === "Escape") find.click(); };
  findBar.append(query, matches, action("Clear", () => { query.value = ""; filter(); query.focus(); }));
  find.id = "findTalks";
  head.append(about, theme, reload, find, members, admin, account);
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
  input.placeholder = "Write a message…";
  input.setAttribute("aria-label", "Public message");
  const quote = entry("div", "", "talk-quote");
  const hint = entry("div", "", "talk-read");
  hint.append(entry("span", signIn), action(accountLabel, openAccount, "talk-button talk-primary"));
  const footer = entry("div", "", "talk-footer");
  const post = named("button", "post", "btn btn-primary");
  post.textContent = "Post";
  post.type = "submit";
  const suggestions = named("div", "talkMentions", "talk-mentions");
  suggestions.hidden = true;
  suggestions.setAttribute("role", "listbox");
  suggestions.setAttribute("aria-label", "Mention a member");
  input.setAttribute("aria-controls", suggestions.id);
  input.setAttribute("aria-autocomplete", "list");
  footer.append(input, post, suggestions);
  composer.append(quote, footer, entry("div", "Public · 1,000 characters · No links or private information", "talk-caption"));
  main.append(head, findBar, pin, feed, latest, hint, composer, error);
  root.append(main);

  function closePicker(focus = false) {
    if (!picker) return;
    const {panel, trigger, events} = picker;
    picker = null;
    events.abort();
    panel.remove();
    trigger.setAttribute("aria-expanded", "false");
    if (focus) trigger.focus({preventScroll:true});
  }

  function togglePicker(id, trigger, restore = null) {
    const again = picker?.trigger === trigger;
    closePicker();
    if (again || pending || !viewer) return;
    const panel = entry("div", "", "talk-reaction-picker");
    panel.setAttribute("role", "group");
    panel.setAttribute("aria-label", "Choose a reaction");
    const events = new AbortController();
    picker = {id, panel, trigger, events};
    for (const symbol of emoji) {
      const choice = action(symbol, () => {
        closePicker(true);
        submit({id, emoji:symbol});
      });
      panel.append(choice);
    }
    const header = trigger.closest(".post-author");
    header.append(panel);
    const area = feed.getBoundingClientRect();
    const box = header.getBoundingClientRect();
    if (area.bottom - box.bottom < panel.offsetHeight + 8 && box.top - area.top > area.bottom - box.bottom) {
      panel.classList.add("talk-picker-above");
    }
    trigger.setAttribute("aria-expanded", "true");
    const dismiss = e => {
      if (!panel.contains(e.target) && !trigger.contains(e.target)) closePicker();
    };
    const opts = {signal:events.signal, capture:true};
    document.addEventListener("pointerdown", dismiss, opts);
    document.addEventListener("focusin", dismiss, opts);
    document.addEventListener("keydown", e => {
      if (e.key === "Escape") { e.preventDefault(); closePicker(true); }
    }, opts);
    panel.addEventListener("keydown", e => {
      if (!["ArrowLeft", "ArrowRight"].includes(e.key)) return;
      e.preventDefault();
      const index = Array.from(panel.children).indexOf(e.target);
      panel.children[(index + (e.key === "ArrowLeft" ? -1 : 1) + emoji.length) % emoji.length].focus();
    });
    const choice = panel.children[restore] || panel.firstChild;
    choice.focus({preventScroll:true});
    if (restore === null) {
      const row = trigger.closest(".talk-row");
      if (row.offsetHeight <= feed.clientHeight) row.scrollIntoView({block:"nearest"});
      panel.scrollIntoView({block:"nearest"});
    }
  }

  function hideSuggestions() {
    suggestionToken = null;
    suggestions.hidden = true;
    suggestions.replaceChildren();
    input.removeAttribute("aria-activedescendant");
  }

  function currentHandle() {
    const pos = input.selectionStart;
    if (input.selectionEnd !== pos) return null;
    const match = input.value.slice(0, pos).match(/(?:^|[^\p{L}\p{N}_@])@([a-zA-Z0-9_]{0,24})$/u);
    if (!match) return null;
    const suffix = input.value.slice(pos).match(/^[a-zA-Z0-9_]*/)[0];
    return {start:pos - match[1].length - 1, end:pos + suffix.length, prefix:match[1].toLowerCase()};
  }

  function mention(name) {
    if (!viewer || pending) return;
    members.open = false;
    hideSuggestions();
    const token = currentHandle();
    const start = token?.start ?? input.selectionEnd;
    const end = token?.end ?? start;
    const left = input.value.slice(0, start), right = input.value.slice(end);
    const insert = (/[\p{L}\p{N}_@]$/u.test(left) ? " " : "") + "@" + name + (/^\s/.test(right) ? "" : " ");
    input.focus();
    if ((left + right).match(/@\w+/g)?.length >= 4) {
      error.textContent = "Use up to four mentions per message.";
      return;
    }
    if (left.length + insert.length + right.length > input.maxLength) {
      error.textContent = "Shorten your message to add this mention.";
      return;
    }
    input.setRangeText(insert, start, end, "end");
    if (/^\s/.test(right)) input.setSelectionRange(start + insert.length + 1, start + insert.length + 1);
    error.textContent = "";
  }

  function selectOption(index) {
    const choices = suggestions.children;
    activeOption = (index + choices.length) % choices.length;
    for (let i = 0; i < choices.length; i++) choices[i].setAttribute("aria-selected", String(i === activeOption));
    input.setAttribute("aria-activedescendant", choices[activeOption].id);
    choices[activeOption].scrollIntoView({block:"nearest"});
  }

  function validSuggestion() {
    const token = currentHandle();
    return token && suggestionToken && token.start === suggestionToken.start &&
      token.end === suggestionToken.end && token.prefix === suggestionToken.prefix;
  }

  function suggest(preferred = null) {
    hideSuggestions();
    const token = currentHandle();
    if (!token || !viewer || pending) return;
    const names = handles.filter(name => name.startsWith(token.prefix)).slice(0, 6);
    if (!names.length) return;
    suggestionToken = token;
    names.forEach((name, index) => {
      const option = action("@" + name, () => {
        if (validSuggestion()) mention(name);
        else hideSuggestions();
      }, "talk-option");
      option.setAttribute("role", "option");
      option.id = "talk-option-" + index;
      option.tabIndex = -1;
      option.onmousedown = e => e.preventDefault();
      suggestions.append(option);
    });
    suggestions.hidden = false;
    selectOption(Math.max(0, names.indexOf(preferred)));
  }
  input.addEventListener("input", e => e.isComposing ? hideSuggestions() : suggest());
  input.addEventListener("click", () => suggest());
  input.addEventListener("blur", hideSuggestions);
  input.addEventListener("keyup", e => {
    if (["ArrowLeft", "ArrowRight", "Home", "End"].includes(e.key)) suggest();
  });

  function filter() {
    const key = query.value.trim().toLowerCase();
    let n = 0;
    for (const row of feed.querySelectorAll(".talk-row")) {
      const msg = history.get(Number(row.dataset.id));
      row.hidden = !!key && !!msg && !("@" + msg.username + " " + msg.text).toLowerCase().includes(key);
      if (!row.hidden) n++;
    }
    matches.textContent = key ? n + " found" : "";
  }

  function access() {
    composer.hidden = !viewer;
    hint.hidden = !!viewer;
    post.disabled = pending || missingReply;
    input.disabled = pending;
    reload.disabled = older.disabled = pending || loading;
    admin.hidden = !moderate || !founder(viewer);
    account.textContent = viewer ? "@" + viewer.username : accountLabel;
    account.title = viewer ? "Talks account · @" + viewer.username : accountLabel;
  }

  function reply(message) {
    replyTo = message;
    missingReply = false;
    post.disabled = pending;
    quote.hidden = !message;
    quote.replaceChildren();
    if (message) quote.append(entry("span", "Replying to " + excerpt(message)), action("Cancel", () => {
      reply(null);
      input.focus();
    }));
  }

  function identify(user) {
    const next = validUser(user) ? user : null;
    if (viewer?.username !== next?.username || founder(viewer) !== founder(next)) {
      closePicker();
      hideSuggestions();
      handles = [];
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
    closePicker();
    hideSuggestions();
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
        if (!findBar.hidden) {
          query.value = "";
          findBar.hidden = true;
          find.setAttribute("aria-expanded", "false");
        }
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
    if (text && !composer.hidden && !missingReply) submit(replyTo ? {text, replyTo:replyTo.id} : {text});
  });
  input.addEventListener("keydown", e => {
    if (e.isComposing) return;
    // Holding Enter to accept an autocomplete suggestion must not send a post.
    if (e.key === "Enter" && e.repeat && !e.shiftKey) {
      e.preventDefault();
      return;
    }
    if (!suggestions.hidden && !e.shiftKey) {
      if (!validSuggestion()) {
        hideSuggestions();
        if (e.key === "Enter") e.preventDefault();
        return;
      }
      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        e.preventDefault();
        selectOption(activeOption + (e.key === "ArrowDown" ? 1 : -1));
        return;
      }
      if (e.key === "Enter" || e.key === "Tab") {
        e.preventDefault();
        suggestions.children[activeOption].click();
        return;
      }
      if (e.key === "Escape") {
        e.preventDefault();
        hideSuggestions();
        return;
      }
    }
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      post.click();
    }
  });

  function renderRow(message) {
    const row = entry("li", "", "talk-row");
    row.dataset.id = message.id;
    row.classList.toggle("talk-mine", message.username === viewer?.username);
    const header = author(message, portrait, viewer && mention);
    header.classList.add("post-author");
    const date = new Date(message.createdAt);
    const stamp = entry("time", date.toLocaleString(undefined, {dateStyle:"medium", timeStyle:"short"}), "talk-caption");
    stamp.dateTime = date.toISOString();
    header.append(stamp);
    if (message.pinned) header.append(entry("span", "Pinned", "talk-badge"));
    row.append(header);
    if (message.replyTo) {
      const original = history.get(message.replyTo);
      if (original) {
        const jump = action(excerpt(original), () => {
          if (!findBar.hidden && query.value) {
            query.value = "";
            filter();
          }
          const target = feed.querySelector('.talk-row[data-id="' + original.id + '"]');
          if (!target) return;
          target.tabIndex = -1;
          target.focus({preventScroll:true});
          target.scrollIntoView({block:"center"});
        }, "talk-excerpt");
        jump.title = "Go to original message";
        row.append(jump);
      } else row.append(entry("div", "Earlier message unavailable", "talk-excerpt"));
    }
    row.append(messageBody(message, viewer));
    const tools = entry("div", "", "talk-actions");
    if (Number.isSafeInteger(message.id)) {
      const id = message.id;
      if (viewer) {
        const react = tool("Add reaction",
          "M21 12a9 9 0 1 1-9-9m4 2h6m-3-3v6M9 10h.1M15 10h.1M8.5 14a4 4 0 0 0 7 0",
          () => togglePicker(id, react));
        react.setAttribute("aria-expanded", "false");
        react.classList.add("talk-add-reaction");
        const tag = tool("Mention @" + message.username,
          "M16 12a4 4 0 1 1-8 0 4 4 0 0 1 8 0Zm0-4v6a2.5 2.5 0 0 0 5 0v-2a9 9 0 1 0-5 8",
          () => mention(message.username));
        tools.append(react, tag, tool("Reply", "M10 5 3 11l7 6v-4c6 0 9 2 11 6-1-8-4-10-11-10Z", () => {
          if (pending) return;
          reply(message);
          input.focus();
        }, "Reply"));
      }
      const counts = entry("div", "", "talk-reactions");
      for (const symbol of emoji) {
        const n = message.reactions?.[symbol];
        if (!Number.isSafeInteger(n) || n <= 0) continue;
        const display = symbol + " " + n;
        if (viewer) {
          const b = action(display, () => submit({id, emoji:symbol}), "talk-button talk-reacted");
          b.title = "Toggle " + symbol + " reaction";
          counts.append(b);
        } else counts.append(entry("span", display, "talk-caption"));
      }
      if (counts.childElementCount) row.append(counts);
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
    if (tools.childElementCount) header.append(tools);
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
    // A revoked badge must not survive in cached pages or on an old pin.
    // Forget only cached status, never drafts, scroll history or loaded posts.
    if (data.badgeRevision !== badgeRevision) {
      badgeRevision = data.badgeRevision;
      for (const message of history.values()) delete message.verified;
    }
    const badges = new Map([...people, ...page].map(person => [person.username, person.verified === true]));
    for (const message of history.values()) {
      if (badges.has(message.username)) message.verified = badges.get(message.username);
    }
    status.dataset.fresh = "yes";
    status.textContent = online + " · " + new Date().toLocaleTimeString([], {hour:"2-digit", minute:"2-digit"});
    // Reconcile the refreshed page, including any removals, while keeping
    // the older pages the reader has explicitly loaded.
    const cursor = Number.isSafeInteger(data.nextBefore) && data.nextBefore > 0 ? data.nextBefore : null;
    const firstPage = !last;
    // A page boundary alone is not evidence of deletion. Block a stale
    // reply only when the refreshed page actually covers its target.
    if (replyTo && !before && (!cursor || replyTo.id >= cursor) &&
        !page.some(post => post.id === replyTo.id) && pinned?.id !== replyTo.id) {
      missingReply = true;
      post.disabled = true;
      quote.firstChild.textContent = "Original no longer available. Cancel the reply or choose another post.";
    }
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
    const openId = picker?.id;
    const focused = document.activeElement;
    const focusRow = feed.contains(focused) && focused.closest(".talk-row");
    const focusIndex = picker ? Array.from(picker.panel.children).indexOf(focused) : -1;
    const preferred = suggestions.children[activeOption]?.textContent.slice(1);
    closePicker();
    handles = Array.from(new Set([...people, ...batch.slice().reverse()].map(user => user.username)))
      .filter(name => name !== "everyone" && name !== "here");
    const rows = batch.map(renderRow);
    if (!rows.length) {
      const empty = entry("li", "", "talk-empty");
      empty.append(entry("strong", "Welcome to Talks"), entry("span", viewer ? "Write the first message for the community." : "Join the QCoin community in one public conversation."));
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
    if (openId && root.getClientRects().length) {
      const trigger = feed.querySelector('.talk-row:not([hidden])[data-id="' + openId + '"] .talk-add-reaction');
      if (trigger) togglePicker(openId, trigger, focusIndex);
    } else if (focusRow && focused.matches("button")) {
      const controls = feed.querySelectorAll('.talk-row:not([hidden])[data-id="' + focusRow.dataset.id + '"] button');
      const same = Array.from(controls).find(b => b.className === focused.className &&
        b.getAttribute("aria-label") === focused.getAttribute("aria-label") && b.textContent === focused.textContent);
      same?.focus({preventScroll:true});
    }
    if (preferred && document.activeElement === input) suggest(preferred);
    count.textContent = "Members · " + people.length;
    count.title = "Authors on this page";
    list.replaceChildren(...people.map(p => author(p, portrait, viewer && mention)));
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
      if (revision === current) delete status.dataset.fresh;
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
    delete status.dataset.fresh;
    status.textContent = "Loading messages…";
  }
  reply(null);
  access();
  return {root, refresh, reset, identify};
}
