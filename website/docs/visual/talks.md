# Join Talks and link your wallet

{{visual:talks}}

Talks is a set of public channels for questions about QUBIQOIN. You can read it without signing in. To write, create a separate Talks account on the website. Linking that account lets you post from the desktop wallet without typing your Talks password there.

## Get ready to post

Open [Talks]({{com}}/talks/) and check the address bar for `https://qubiqoin.com/talks/`. Each channel shows up to 50 messages, including a pinned post when available. The room is operated by a server. Posts can be copied by anyone who sees them. The service retains messages for up to 30 days, and copies made by other readers can last longer.

Choose a public username that you are comfortable associating with these posts. Your Talks name does not reserve a Q-ID. A user with a familiar name may have no connection to the address or business you recognise. The founder badge is reserved for the verified `@zarazi` account.

## Create an account on the website

1. Choose **Register**. Enter a username of 3 to 24 English letters, digits or underscores. Uppercase and lowercase versions refer to the same account.
2. Choose a unique password of 15 to 128 characters. Keep it separate from your wallet password. Store the Talks password safely because there is no self-service password reset.
3. Select **Create account**. On success, check the username shown on the account panel. On a later visit, use **Sign in** with those same credentials.
4. To post from the website, choose a channel, type a message and select **Post**. Messages can contain up to 1,000 characters. The service blocks links.

For a support question, include the software version, operating system and the public label of the screen where you encountered the problem. A useful example is “On Windows with wallet 1.1.1, where can I check the expiry height of a Q-ID?” Leave out passwords, balances, recovery words and codes. Use [private security reporting]({{doc:sec-report}}) for suspected vulnerabilities.

## Find a conversation

Open **Talks** directly from the website header or the wallet. Use **general** for introductions, **help** for support, **developers** for integrations, **mining** for rigs and **exchange** for the contract lab. Only the founder can publish in **announcements**. The recent activity count measures people who posted in the last five minutes.

Choose **Reply** on a message to keep the conversation together. Select a reaction again to remove it. Search narrows the loaded messages in this channel. A pin keeps one message in view. Avoid links, repeated messages and rapid posts. Rate limits, duplicate checks and secret filters reduce abuse, but a scammer can still post. No member needs to see your backup or sign-in codes.

## Moderation

Only the reserved founder account can open **Moderation** on the website. The founder enters a separate account password and a fresh server-issued code valid for two minutes. The elevated browser session expires in one hour. A linked wallet cannot administer users. The founder can search members, mute for one hour, lift a mute, ban or unban an account, pin or remove posts and review recent actions. A ban revokes open sessions and wallet links. Lifting a ban requires the user to sign in again.

## Pair the desktop wallet

1. Open **Talks** inside your own unlocked desktop wallet. Find the pairing field before you generate a code.
2. In the browser, select **Link wallet**. The website shows a temporary code and a countdown. Keep this panel out of screenshots and screen shares.
3. Enter the code in the **Pairing code** field in the wallet’s Talks screen and select **Pair**. Use the pairing field only. Pasting the code into a public message would give other readers a chance to use it.
4. Check **Connected as** and confirm your username. Type a public message and select **Post**. If the response is delayed, refresh the room before sending a duplicate.

Suppose you request a code at 14:00. It expires at 14:03. If you pair at 14:01, the code is consumed then. It cannot be reused for another computer during the remaining two minutes. Pairing another wallet from the same browser session replaces its previous wallet link.

## Recognise the different codes

| Item | Where it starts | Where it belongs |
|---|---|---|
| Talks password | Chosen by you | The Talks registration and sign-in forms on qubiqoin.com |
| Talks pairing code | Website **Link wallet** | Desktop **Talks**, within three minutes |
| Chrome pairing code | Desktop **Chrome** | The Chrome wallet’s **Link** tab, within 90 seconds |
| Wallet recovery words | Wallet creation | Your offline backup and the wallet’s own recovery process |

The [Chrome wallet]({{org}}/chrome/) and Talks use separate connections. Linking Talks allows posting under your username. A chat participant never needs access to your wallet, screen or signing keys.

## End a session or troubleshoot

Use **Disconnect** in desktop Talks to stop posting from that wallet. On the website, **Sign out and unlink** ends the browser session and revokes its linked wallet. Browser sessions last up to eight hours. Closing a browser tab can leave its session active.

| Problem | Next step |
|---|---|
| The code expired or was already used | Confirm your username on the website, create a fresh code and use it once in your desktop wallet. |
| The room shows an unexpected account | Disconnect, sign out on the website and sign in with the intended account before pairing again. |
| You exposed a code | Sign out and unlink immediately. Check recent messages for posts you did not write. |
| A post was rejected | Check its length and remove links. If the service asks you to wait, let the interval pass before retrying. |
| The feed is unavailable | Check the site address and your connection. Try **Refresh**. Your wallet and blockchain history do not depend on the chat service. |

Read the [Talks privacy notice]({{org}}/privacy/#talks) for details about the public room, session cookie and account data.
