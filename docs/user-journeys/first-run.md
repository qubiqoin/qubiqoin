# First run: from nothing to the first payment

What a person goes through with the QUBIQOIN desktop wallet the first time, written from
what was actually observed on 2026-12-04 with the release build, not from the design.

Where each statement comes from:

- **Run**: the recorded end-to-end run on a private Devnet of one computer
  (`docs/evidence/wallet/e2e-result.json`, 94 checks, 0 failed, 22 min 48 s). It drives the
  wallet through its own local API, the way its page does. Times below are from this run.
  The computer was busy with other builds and tests while it ran, which shows in everything
  that computes (signing above all); the range over the complete runs of the same day
  is given in brackets, and its low end is the less loaded machine.
- **Seen**: the real page of the running wallet in the screenshots of
  `docs/evidence/wallet/` (file names in brackets), and the wallet's own native window looked
  at on the screen.
- **Not observed** is said where it applies.

Devnet is the only place where this journey exists today. Mainnet has not launched, and the
wallet says so instead of pretending (step 2). Devnet coins are test coins without value.

## 1. Install

**Not observed: no packaged installer was built or run for this journey.** The repository
has an installer program (`apps/qubiqoin-setup`), but no release with a payload exists yet.
What was used is three programs side by side:
`qubiqoin-wallet.exe` (the window), `qubiqoind.exe` (the DNA, the node) and
`qubiqoin-miner.exe`. The wallet starts the other two itself; they must sit next to it. A
person gets them today by building the workspace. Signed releases, an installer, a start
menu entry and automatic updates are not part of this build: the Settings tab says "Updates
are not available in this build" [21], which is true, because no release key is compiled in.
The wallet has the code to download a signed release, verify it and start its installer
after a click (`src/install.rs`); without a release key that code refuses at its first line,
and it has only ever run in tests, with a test key and a harmless file.

Friction: until there is an installer this step is for developers only.

## 2. First start: mainnet has not launched

Seen: the wallet opens on mainnet, its default. The whole window is one honest screen: "The
QUBIQOIN Network has not launched yet", no balance, no address, no Create button, nothing to
mine [60, 61]. Run: on mainnet the wallet starts no DNA and no miner, and the API refuses to
create a wallet there.

The one useful action is **Switch to Devnet**. Seen in the native window: the window closes
and the wallet starts again on Devnet by itself within a few seconds, in front of the
other windows. The top bar then carries "Devnet: test coins, no value" on every screen.

Friction: a first-time user's first screen is a "not yet". That is the truth today, and it
goes away with the launch; it is not something the wallet should soften.

## 3. The DNA starts

Seen: a splash with the real stages, "Starting the DNA", "Checking the network", "Verifying
headers", "Ready" [01]. Run: 2.9 s from starting the wallet to a DNA that is ready (2.3 to
2.9 s; an empty Devnet chain, nothing to download).

Not observed: the same step on a chain with history. A Full DNA downloads and checks the
whole chain first; the splash then shows "Verifying blocks: N of M" from real numbers, and
how long that takes on a real network is unknown until there is one. The wallet also checks
every header again itself, from the genesis block, on every start: with a long chain that
adds time each start (the checked headers are not kept on disk yet).

## 4. Create a wallet

Seen: "Welcome to QUBIQOIN" with two choices, create or restore [40]. Create asks for a
name and a password, typed twice. The strength line reacts while typing; a short password is
refused with a reason [42]. Run: creating the wallet took 3.9 s (1.4 to 3.9 s), most of it
the deliberate slowness of the password hashing (Argon2id with 256 MiB).

Restore, for someone who has a phrase: the page says at which position the first wrong word
is, not just "invalid" [41].

## 5. Back up the recovery phrase

Seen: 24 lines, each a word, a hyphen and two digits, for example `orbit-42`, with a notice
that the digits are part of the phrase, and five lines of safe practice (paper, offline,
two places, never typed into a website, the password is not a backup) [43, with the sample
words of the screenshot mode, never a real phrase]. After ticking "I wrote down all 24
words" the wallet asks for four of them by position. Wrong answers are marked field by
field and named by position [45]. "Do this later" is allowed; a warning line then stays at
the top of every screen, and Security shows the backup as not confirmed, until it is done.

Run: the phrase is shown once at creation; no word of it and no password appears in the
wallet's log or output (checked for all 48 words of the two test wallets).

Friction:
- Words with digits are unusual. Someone who has used other wallets will try to write the
  words without the numbers. The notice says it, and the confirmation catches it, but only
  for the four words asked.
- 24 handwritten word-number pairs take a few minutes. There is no printable sheet.

## 6. The first question: your DNA

Seen: one dialog, once: the wallet runs its own DNA (Full, the default); "Let other DNAs
connect to mine" is on; "Ask my router to open the port (UPnP)" is off until the user turns
it on [46]. On Devnet the dialog says that the DNA listens on this computer only whatever is
chosen. Then the Overview of an empty wallet: 0.00 QBQ, "Price forming" and no value in any
other currency [47].

## 7. Start mining

Seen: the Mining tab says "Stopped" and "It never starts by itself". The device list comes
from the miner; on the test computer "Automatic" meant the graphics card. A CPU limit (half
the cores by default) and "Resume mining after a restart" (off by default) are below [05].
Run: mining did not start when the wallet started, nor when it was created or unlocked;
one press of Start started the real miner (the run used the CPU with 2 threads).

The tab states the rule in one sentence: shares must be included within 4 blocks; rewards
are proportional when miners follow the reference software [06].

## 8. First accepted share

Run: 0.45 s after Start (0.25 to 0.45 s). Seen: the state line changes to "Mining", "Searching at height N
on CPU, 2 threads. Share accepted at height N", the counter of accepted shares goes up, and
the measured hashrate appears with the miner's first report (about 350 kH/s on two threads)
[06, 29]. For the first seconds the hashrate reads "-" with the reason next to it.

Friction: under half a second is Devnet with one miner at the lowest difficulty. On a real
network the first share of a small miner can take much longer; the page then shows "Mining"
and zero shares, and the calculator on the same tab is the only hint of how long.

## 9. First payout

Run: the first mining payout was in the wallet's history, and spendable, 4.0 s after Start
(1.2 to 4.0 s). Seen: the tab shows the five stages a reward goes through,
each with the real figure: unpaid credits, eligible at height, queued, immature, spendable
[07]. The payout goes to the wallet's separate mining address [14].

Friction, the largest of the journey: **these seconds are Devnet's rules** (a payout every 4
blocks, spendable 2 blocks later, and the first blocks of an empty chain arrive several per
second). On mainnet the same rules are 360 blocks and then 100 blocks, at a target of one
block per minute: about six hours to the first payout and about an hour and forty minutes
more until it can be spent, for a miner whose shares are accepted throughout. The stages
are shown, but a newcomer on mainnet will mine for hours with a balance of 0.00.

## 10. First send

Seen: Send takes an address or a Q-ID name. The full address is repeated under the field as
soon as it is valid; Transaction Guard reports on the recipient [09]. Review shows amount,
fee, total, size in bytes, inputs, signatures to make, the expected signing time measured
on this computer, and once that the payment is public [10]. Then "Signing input 1 of N" with
a real progress line and a Stop button [11], and "Sent" with the transaction id [13].

Run:
- One input: signed, checked against the consensus rules by the wallet itself and handed to
  the network in 11.6 s on the busy machine (2.5 to 11.6 s). The transaction was 37,244
  bytes; the fee at the normal rate was 0.00037244 QBQ.
- Confirmed in a block after 37 s (15 to 79 s; Devnet blocks arrive irregularly).
- Six inputs: 4 signatures after 14.6 s, then stopped on purpose. Nothing was sent, the plan
  and the four signatures were kept; continuing made the other two and sent, 23.8 s. (In
  the screenshot run the stop came before the first signature was finished: "stopped after
  0 of 6" [12].) A stop always means that nothing is sent, also when it arrives while the
  last signatures are being made.
- The second wallet received exactly what was sent, and the page of a locked wallet shows
  no balance, no history and no address.

Friction:
- **Size and time are the price of two post-quantum signatures.** Every coin spent adds
  about 37 kB and one signature of several seconds; four are made at a time, and a round of
  four took 9.4 s on the busy machine (2.7 to 9.4 s).
  A wallet that has collected many small mining payouts pays for each when it spends them;
  one transaction takes at most 28 inputs. Review states all of it before signing.
- A newly mined coin cannot be sent the moment it appears: see step 9.
- On Devnet there is no block explorer to open a transaction in; the detail dialog says so
  and shows inputs and outputs from the wallet's own DNA [16].

## What else was tried in the same run

- A Q-ID name: looked up, registered (two steps, which the wallet carries out by itself and
  explains while waiting: 151 s, 53 to 151 s), pointed at the second wallet,
  paid by name, renewed and transferred [17, 34]. Friction: the second step needs the wallet
  unlocked; if the automatic lock comes first, the registration waits and says so.
- Light DNA: switched in 1.6 s and back in 1.0 s with balances unchanged; the wallet's own
  DNA was stopped and its chain data kept [31, 32]. Friction: Light DNA needs the address of
  a node typed in; there is no list to choose from.
- Lock and quit: the wallet locked itself 64 s after the last input with the setting at one
  minute; Quit ended the miner and the DNA in order in 0.1 s, and none of the three
  processes was left.

## Remaining friction, in order of weight

1. No packaged installer and no signed release; updates are honestly unavailable in this
   build, and installing by itself has never run outside tests.
2. Mainnet does not exist yet; everything above is Devnet.
3. Hours to the first spendable payout on mainnet, against seconds on Devnet.
4. 37 kB and a signature of seconds per coin spent; many small payouts make large, slow
   payments.
5. A recovery phrase of 24 words with digits, written by hand, with no printable sheet.
6. Headers are checked again from the genesis block at every start.
7. Light DNA needs a node address typed by hand.
8. The DNA Map is empty on Devnet (no DNA publishes a position), and no explorer exists for
   Devnet transactions.
9. Switching between mainnet and Devnet restarts the wallet.
10. Not in the wallet at all: selling a name, an address book, raising the fee of a pending
    payment, message signing, removing a wallet file from inside the wallet.
