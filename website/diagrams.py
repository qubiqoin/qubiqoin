"""Diagrams of the sites, drawn as inline SVG at build time. Python standard library only.

Every diagram is plain geometry with CSS classes (.dg-*), coloured by the design tokens in
site.css, so it follows the theme. No style attribute, no script, no external reference: it
works under "style-src 'self'". Each one carries a <title>, a <desc> and a visible text
version (a <details> under the figure), so nothing depends on seeing the picture.

Diagrams are 400 units wide and flow downwards, which keeps the lettering readable on a phone.
Numbers shown in a diagram are taken from specdata (the consensus specification).
"""
import html

W = 400


def _e(s):
    return html.escape(str(s), quote=True)


class Dg:
    def __init__(self, name, height, title, steps):
        self.name, self.h, self.title, self.steps = name, height, title, steps
        self.parts = []

    def box(self, x, y, w, h, lines, cls="", sub=()):
        """A rounded box with centred lines: `lines` in the heading weight, `sub` lighter."""
        self.parts.append(f'<rect class="dg-box {cls}" x="{x}" y="{y}" width="{w}" height="{h}" rx="10"/>')
        rows = [(t, "dg-t") for t in lines] + [(t, "dg-s") for t in sub]
        gap = 16
        top = y + h / 2 - (len(rows) - 1) * gap / 2 + 4.5
        for i, (t, c) in enumerate(rows):
            self.parts.append(f'<text class="{c}" x="{x + w / 2}" y="{top + i * gap:.1f}" text-anchor="middle">{_e(t)}</text>')
        return self

    def arrow(self, x1, y1, x2, y2, label=None, dashed=False, label_dx=8, anchor="start"):
        cls = "dg-a dashed" if dashed else "dg-a"
        self.parts.append(f'<path class="{cls}" d="M{x1} {y1}L{x2} {y2}"/>')
        dx, dy = x2 - x1, y2 - y1
        n = (dx * dx + dy * dy) ** 0.5 or 1
        ux, uy = dx / n, dy / n
        ax, ay = x2 - ux * 8, y2 - uy * 8
        self.parts.append(f'<path class="dg-h" d="M{x2} {y2}L{ax - uy * 4.5:.1f} {ay + ux * 4.5:.1f}L{ax + uy * 4.5:.1f} {ay - ux * 4.5:.1f}Z"/>')
        if label:
            self.text((x1 + x2) / 2 + label_dx, (y1 + y2) / 2 + 4, label, "dg-l", anchor)
        return self

    def line(self, x1, y1, x2, y2, dashed=False):
        self.parts.append(f'<path class="dg-a{" dashed" if dashed else ""}" d="M{x1} {y1}L{x2} {y2}"/>')
        return self

    def text(self, x, y, s, cls="dg-l", anchor="middle"):
        self.parts.append(f'<text class="{cls}" x="{x}" y="{y}" text-anchor="{anchor}">{_e(s)}</text>')
        return self

    def html(self, caption=None):
        tid, did = f"dg-{self.name}-t", f"dg-{self.name}-d"
        steps = "".join(f"<li>{_e(s)}</li>" for s in self.steps)
        cap = f'<p class="dg-cap">{_e(caption or self.title)}</p>'
        return (f'<figure class="diagram" id="diagram-{self.name}">'
                f'<svg class="dg" viewBox="0 0 {W} {self.h}" role="img" aria-labelledby="{tid} {did}" focusable="false">'
                f'<title id="{tid}">{_e(self.title)}</title><desc id="{did}">{_e(" ".join(self.steps))}</desc>'
                + "".join(self.parts) + "</svg>"
                f'<figcaption>{cap}<details class="dg-alt"><summary>Text version of this diagram</summary><ol>{steps}</ol></details></figcaption></figure>')


def n(v):
    return f"{v:,}"


# ------------------------------------------------------------------ the diagrams

def pqdual(c):
    d = Dg("pq-dual", 372, "PQ-DUAL-v1: two signatures over one message, both required", [
        "The wallet builds one 32-byte message A. It commits to the network, the genesis block, the transaction, the output being spent, the policy branch and the signer's complete key bundle.",
        f"The same message is signed twice: with ML-DSA-87 (FIPS 204, lattice-based, a {n(c['ml_sig_bytes'])}-byte signature) and with SLH-DSA-SHAKE-256s (FIPS 205, hash-based, a {n(c['slh_sig_bytes'])}-byte signature). Each uses its own context string.",
        "A DNA verifies both. The authorization is valid only if the ML-DSA-87 signature verifies AND the SLH-DSA-SHAKE-256s signature verifies.",
        "If both verify, the spend is accepted. If either fails, or one is missing, the spend is rejected. There is no mode in which one signature is enough.",
    ])
    d.box(60, 10, 280, 62, ["32-byte message A"], "accent", ["network + genesis + transaction", "+ spent output + branch + key bundle"])
    d.arrow(130, 72, 100, 108).arrow(270, 72, 300, 108)
    d.box(14, 110, 178, 78, ["ML-DSA-87"], "", ["FIPS 204 · lattice-based", f"signature {n(c['ml_sig_bytes'])} bytes"])
    d.box(208, 110, 178, 78, ["SLH-DSA-SHAKE-256s"], "", ["FIPS 205 · hash-based", f"signature {n(c['slh_sig_bytes'])} bytes"])
    d.arrow(103, 188, 160, 226).arrow(297, 188, 240, 226)
    d.box(130, 228, 140, 44, ["both must verify"], "strong")
    d.arrow(170, 272, 110, 308).arrow(230, 272, 290, 308)
    d.box(14, 310, 178, 52, ["Spend accepted"], "ok", ["both signatures valid"])
    d.box(208, 310, 178, 52, ["Spend rejected"], "bad", ["one invalid or missing"])
    return d.html("PQ-DUAL-v1: how one input is authorized.")


def sighash(c):
    d = Dg("sighash", 420, "From a transaction to the message that is signed", [
        "DOMAIN is the tagged hash of the chain id and the genesis hash. It binds a signature to one network.",
        "P is the preimage: DOMAIN, the sighash flag, the transaction version, hashes of the inputs, the spent outputs and the outputs that the flag commits to, the commitment of the spent output and the branch number.",
        "M is the tagged SHA3-256 hash of P: the signature hash.",
        "A is the tagged hash of M together with the signer's key_id, which is the hash of the complete key bundle. A is 32 bytes.",
        "Both signature components sign A, each under its own context string.",
    ])
    d.box(14, 10, 178, 54, ["DOMAIN"], "", ["chain id + genesis hash"])
    d.box(208, 10, 178, 54, ["Transaction"], "", ["inputs, outputs, flag"])
    d.arrow(103, 64, 150, 96).arrow(297, 64, 250, 96)
    d.box(70, 98, 260, 70, ["Preimage P"], "accent", ["DOMAIN · flag · version · hashed parts", "commitment of spent output · branch"])
    d.arrow(200, 168, 200, 196, 'H("Qubiqoin/sighash/v1", P)')
    d.box(120, 198, 160, 42, ["M (32 bytes)"], "")
    d.arrow(200, 240, 200, 268, 'HP("Qubiqoin/auth/v1", M, key_id)')
    d.box(120, 270, 160, 42, ["A (32 bytes)"], "strong")
    d.arrow(170, 312, 110, 346).arrow(230, 312, 290, 346)
    d.box(14, 348, 178, 60, ["ML-DSA-87 signs A"], "", ["context", "…/pqdual-v1/ml-dsa-87"])
    d.box(208, 348, 178, 60, ["SLH-DSA signs A"], "", ["context", "…/pqdual-v1/slh-dsa-shake-256s"])
    return d.html("The message chain: P, then M, then A.")


def reward_flow(c):
    iv, mat = c["payout_interval"]["mainnet"], c["maturity"]["mainnet"]
    d = Dg("reward-flow", 566, "The flow of mining rewards, from a block to spendable coins", [
        "Each block adds its subsidy and all transaction fees, name fees included, to the reward pool kept by consensus.",
        f"Every share a block records, and the block's own header, is credited a slice of the pool: one 256th for a share of ordinary weight. About {c['share_ratio']} shares are found per block.",
        "Credits accumulate in an account per payout address. A credit is not a coin yet.",
        f"Eligibility: {n(iv)} blocks after the account's first credit, the account becomes eligible for payout.",
        f"Queue: eligible accounts are paid in full, oldest first, at most {c['payouts_per_block']} accounts per block.",
        f"A payout is a reward output created by consensus. Maturity: it can be spent {mat} blocks after the block that paid it, with both signatures like any other output.",
    ])
    d.box(14, 10, 178, 50, ["Block subsidy"], "", ["5 QBQ, halving"])
    d.box(208, 10, 178, 50, ["Fees"], "", ["transactions and names"])
    d.arrow(103, 60, 160, 92).arrow(297, 60, 240, 92)
    d.box(90, 94, 220, 56, ["Reward pool"], "accent", ["held by consensus, public"])
    d.arrow(200, 150, 200, 184, "each share: 1/256 of the pool")
    d.box(90, 186, 220, 56, ["Account per payout address"], "", ["unpaid credits, not coins yet"])
    d.arrow(200, 242, 200, 276, f"{n(iv)} blocks after first credit")
    d.box(90, 278, 220, 46, ["Eligible"], "strong")
    d.arrow(200, 324, 200, 358, f"oldest first, {c['payouts_per_block']} accounts per block")
    d.box(90, 360, 220, 56, ["Reward output"], "", ["created by consensus, immature"])
    d.arrow(200, 416, 200, 450, f"{mat} blocks")
    d.box(90, 452, 220, 56, ["Spendable QBQ"], "ok", ["spent with both signatures"])
    d.text(200, 536, "Eligibility and maturity are rules about block counts,", "dg-n")
    d.text(200, 552, "not a promise of payment at fixed times.", "dg-n")
    return d.html("The reward flow on mainnet.")


def qid_register(c):
    lo, hi = c["commit_min"]["mainnet"], c["commit_max"]["mainnet"]
    per, gr = c["qid_period"]["mainnet"], c["qid_grace"]["mainnet"]
    d = Dg("qid-register", 520, "Registering a Q-ID name: commit, wait, register", [
        "Commit: a transaction creates a NAME_COMMIT output. It publishes only a hash of the name, a random salt, the future owner, the target address and the policy that controls the output. The name itself stays secret, and the target is fixed.",
        f"Wait: at least {lo} blocks and at most {n(hi)} blocks must pass.",
        "Register: a second transaction spends the commitment and creates the NAME output, revealing the name and the salt. It pays the name fee, which goes to the reward pool.",
        f"The record is active for {n(per)} blocks. The name resolves to its target address.",
        f"After expiry comes a grace period of {n(gr)} blocks: the name no longer resolves, and only its owner can renew it.",
        "After the grace period the name is available to anyone again.",
    ])
    d.box(60, 10, 280, 62, ["1. Commit"], "accent", ["NAME_COMMIT output publishes hash(name,", "salt, owner, target, committer)"])
    d.arrow(200, 72, 200, 112, f"wait {lo} to {n(hi)} blocks")
    d.box(60, 114, 280, 62, ["2. Register (reveal)"], "accent", ["spends the commitment, reveals name", "and salt, pays the name fee"])
    d.arrow(200, 176, 200, 212)
    d.box(60, 214, 280, 56, ["Active"], "ok", [f"{n(per)} blocks · resolves to its target"])
    d.arrow(200, 270, 200, 306, "expiry height passes")
    d.box(60, 308, 280, 56, ["Grace"], "warn", [f"{n(gr)} blocks · owner may renew"])
    d.arrow(200, 364, 200, 400, "grace ends")
    d.box(60, 402, 280, 46, ["Available again"], "")
    d.line(340, 336, 372, 336, True).line(372, 336, 372, 242, True)
    d.arrow(372, 242, 342, 242, None, True)
    d.text(378, 292, "renew", "dg-l", "start")
    d.text(200, 480, "Every update, renewal and transfer spends the record,", "dg-n")
    d.text(200, 496, "so it needs the owner's two signatures.", "dg-n")
    return d.html("The life of a name on mainnet.")


def tx_anatomy(c):
    d = Dg("tx-anatomy", 356, "The parts of a QUBIQOIN transaction", [
        "A transaction is a base followed by one witness per input.",
        "The base holds the version, the inputs (each names an earlier output by transaction id and index) and the outputs.",
        "The txid is the tagged hash of the base only, so it does not change when signatures are added.",
        f"Each witness reveals the policy behind the spent output, names the branch used, and carries exactly k authorizations of {n(c['auth_bytes'])} bytes each.",
        "The wtxid is the tagged hash of the whole transaction, base and witnesses.",
    ])
    d.box(14, 10, 372, 150, [], "group")
    d.text(28, 30, "Base", "dg-t", "start")
    d.box(28, 40, 104, 52, ["version"], "", ["u16 = 1"])
    d.box(148, 40, 104, 52, ["inputs"], "", ["txid + index"])
    d.box(268, 40, 104, 52, ["outputs"], "", ["kind + body"])
    d.text(200, 118, "txid = H(\"Qubiqoin/txid/v1\", Base)", "dg-l")
    d.text(200, 140, "36 bytes per input · 41 bytes per PAY output", "dg-n")
    d.box(14, 176, 372, 122, [], "group")
    d.text(28, 196, "Witness, one per input", "dg-t", "start")
    d.box(28, 206, 104, 60, ["policy"], "", ["revealed", "in full"])
    d.box(148, 206, 104, 60, ["branch"], "", ["+ preimage", "if hash lock"])
    d.box(268, 206, 104, 60, ["k × Auth"], "accent", [f"{n(c['auth_bytes'])} bytes", "each"])
    d.text(200, 288, "Auth = key bundle + ML-DSA signature + SLH-DSA signature", "dg-n")
    d.text(200, 326, "wtxid = H(\"Qubiqoin/wtxid/v1\", Base + Witnesses)", "dg-l")
    d.text(200, 346, "A byte is a byte: there is no witness discount.", "dg-n")
    return d.html("Base and witness.")


def payout_timeline(c):
    iv, mat = c["payout_interval"]["mainnet"], c["maturity"]["mainnet"]
    d = Dg("payout-timeline", 250, "Timeline of one payout on mainnet", [
        "Block h: the account receives its first credit since its last payout.",
        f"Block h + {iv}: the account becomes eligible. It is paid in this block if it is among the {c['payouts_per_block']} oldest eligible accounts, otherwise in a later block.",
        "Block p: the payout block creates a reward output with everything the account holds, including credits earned in block p itself.",
        f"Block p + {mat}: the reward output can be spent.",
    ])
    d.line(30, 120, 370, 120)
    for x, top, bot in ((40, "h", "first credit"), (170, f"h + {iv}", "eligible"), (250, "p", "paid"), (360, f"p + {mat}", "spendable")):
        d.parts.append(f'<circle class="dg-dot" cx="{x}" cy="120" r="6"/>')
        d.text(x, 100, top, "dg-t", "middle" if x not in (40, 360) else ("start" if x == 40 else "end"))
        d.text(x, 146, bot, "dg-s", "middle" if x not in (40, 360) else ("start" if x == 40 else "end"))
    d.text(105, 176, "credits accrue", "dg-n")
    d.text(210, 176, "queue", "dg-n")
    d.text(305, 176, "immature", "dg-n")
    d.line(40, 160, 168, 160, True).line(172, 160, 248, 160, True).line(252, 160, 360, 160, True)
    d.text(200, 214, f"At the 60-second target, {iv} blocks are about six hours", "dg-n")
    d.text(200, 230, f"and {mat} blocks about 100 minutes. Blocks arrive irregularly.", "dg-n")
    return d.html("From first credit to spendable coins.")


def _policy(name, title, branches, steps, caption, note=None):
    """A policy as one or two branch boxes that lead to "spend allowed"."""
    two = len(branches) == 2
    rows = max(len(b[2]) for b in branches)
    bh = 64 + rows * 18
    height = 70 + bh + 96 + (36 if note else 0)
    d = Dg(name, height, title, steps)
    d.box(100, 10, 200, 44, ["Output locked to policy"], "accent", [])
    xs = [(14, 178), (208, 178)] if two else [(90, 220)]
    for (x, w), (bt, keys, conds) in zip(xs, branches):
        cx = x + w / 2
        d.arrow(200 if not two else (150 if x < 200 else 250), 54, cx, 78)
        d.box(x, 80, w, bh, [], "")
        d.text(cx, 100, bt, "dg-t")
        d.text(cx, 120, keys, "dg-s")
        for i, cnd in enumerate(conds):
            d.text(cx, 142 + i * 18, cnd, "dg-c")
        d.arrow(cx, 80 + bh, 200 + (0 if not two else (-36 if x < 200 else 36)), 80 + bh + 34)
    d.box(110, 80 + bh + 36, 180, 44, ["Spend allowed"], "ok", [])
    if note:
        d.text(200, 80 + bh + 108, note, "dg-n")
    return d.html(caption)


def template(name, c):
    a = n(c["auth_bytes"])
    if name == "single-owner":
        return _policy("single-owner", "Single-owner policy: one branch, 1-of-1", [("Branch 0", "1-of-1: the owner", ["both signatures of the owner"])], [
            "The output is locked to a policy with one branch.",
            "The branch needs one participant: the owner, who signs with ML-DSA-87 and SLH-DSA-SHAKE-256s.",
            f"The spend is allowed when that one authorization of {a} bytes verifies.",
        ], "Single owner.")
    if name == "multisig":
        return _policy("multisig", "Multisig policy: one branch, k-of-n", [("Branch 0", "k-of-n key bundles (n ≤ 16)", ["exactly k distinct participants", "each signs twice"])], [
            "The output is locked to a policy with one branch that lists n key bundles, at most 16, and a threshold k.",
            "Exactly k distinct participants of the branch must each provide both signatures.",
            f"The spend is allowed when all k authorizations verify. The witness carries k times {a} bytes.",
        ], "Multisig, k-of-n.")
    if name == "timelocked-savings":
        return _policy("timelocked-savings", "Timelocked-savings policy: a threshold plus a time condition", [("Branch 0", "k-of-n key bundles", ["after_height: block height ≥ H", "or after_time: median time ≥ T"])], [
            "The output is locked to a policy with one branch.",
            "The branch needs its signature threshold and a time condition: the spending block's height is at least after_height, or the chain's median time is at least after_time.",
            "Before that height or time no spend is valid, whoever signs. After it, the signatures alone decide.",
        ], "Timelocked savings.")
    if name == "inheritance":
        return _policy("inheritance", "Inheritance policy: an owner branch and a delayed heir branch", [
            ("Branch A: owner", "1-of-1: the owner", ["no condition", "can spend at any time"]),
            ("Branch B: heir", "1-of-1: the heir", ["older: output is at least", "N blocks old"])], [
            "The output is locked to a policy with two branches.",
            "Branch A: the owner can spend at any time with both signatures.",
            "Branch B: the heir can spend with both signatures only when the output is at least N blocks old.",
            "The delay is measured for each output from the block that created it. It restarts only when the owner spends the output to a new one.",
        ], "Inheritance.", "The delay runs per output and restarts only when the owner moves the coins.")
    if name == "escrow":
        return _policy("escrow", "Escrow policy: one branch, 2-of-3", [("Branch 0", "2-of-3: buyer, seller, arbiter", ["any two of the three", "each signs twice"])], [
            "The output is locked to a policy with one branch that lists three key bundles: buyer, seller and arbiter.",
            "Any two of the three must each provide both signatures.",
            "Buyer and seller can settle without the arbiter. The arbiter decides only together with one of them, and cannot move the coins alone.",
        ], "Escrow, 2-of-3.")
    if name == "htlc":
        return _policy("htlc", "Hash time-locked contract: a claim branch and a refund branch", [
            ("Claim", "1-of-1: the recipient", ["hash lock: shows s with", "SHA-256(s) = lock"]),
            ("Refund", "1-of-1: the owner", ["after_height:", "block height ≥ H"])], [
            "The output is locked to a policy with two branches.",
            "Claim: the recipient spends with both signatures and reveals a 32-byte value whose SHA-256 equals the hash lock.",
            "Refund: the owner spends with both signatures once the block height reaches after_height.",
            "From that height on both branches are valid, so the recipient must claim before it.",
        ], "Hash time-locked contract.", "The revealed value becomes public and is not signed.")
    raise KeyError(name)


def render(name, c):
    simple = {"pq-dual": pqdual, "sighash": sighash, "reward-flow": reward_flow, "qid-register": qid_register,
              "tx-anatomy": tx_anatomy, "payout-timeline": payout_timeline}
    if name in simple:
        return simple[name](c)
    return template(name, c)


NAMES = ["pq-dual", "sighash", "reward-flow", "qid-register", "tx-anatomy", "payout-timeline",
         "single-owner", "multisig", "timelocked-savings", "inheritance", "escrow", "htlc"]


# ------------------------------------------------------------------ the emission visual (static form)

def emission_svg(c, eras, shown=8):
    """The halving eras as extruded bars in an isometric view: the static form of the 3D
    emission visual, and what a visitor sees without WebGL. Heights are linear in the block
    subsidy (front row) and in the coins issued by the end of the era (back row)."""
    rows = eras[:shown]
    top_subsidy = rows[0]["subsidy"]
    cap = c["max_supply"]
    w, h = 720, 380
    ox, oy, bw, gap, depth = 70, 300, 46, 26, 22

    def bar(x, y, height, cls):
        hh = max(2.0, height)
        dx, dy = depth * 0.8, -depth * 0.5
        front = f'<path class="em-f {cls}" d="M{x} {y}h{bw}v{-hh:.1f}h{-bw}Z"/>'
        topf = f'<path class="em-t {cls}" d="M{x} {y - hh:.1f}l{dx} {dy}h{bw}l{-dx} {-dy}Z"/>'
        side = f'<path class="em-s {cls}" d="M{x + bw} {y}l{dx} {dy}v{-hh:.1f}l{-dx} {-dy}Z"/>'
        return front + side + topf

    parts = []
    back_y, back_x = oy - 44, ox + 70
    for i, r in enumerate(rows):                      # back row: cumulative issuance
        x = back_x + i * (bw + gap)
        parts.append(bar(x, back_y, r["total"] / cap * 190, "em-cum"))
    for i, r in enumerate(rows):                      # front row: subsidy per block
        x = ox + i * (bw + gap)
        height = r["subsidy"] / top_subsidy * 190
        parts.append(bar(x, oy, height, "em-sub"))
        label = _fmt(r["subsidy"], c)
        parts.append(f'<text class="em-v" x="{x + bw / 2}" y="{oy - max(2.0, height) - 8:.1f}" text-anchor="middle">{label}</text>')
        parts.append(f'<text class="em-x" x="{x + bw / 2}" y="{oy + 18}" text-anchor="middle">era {r["era"]}</text>')
    parts.append(f'<text class="em-k" x="{ox}" y="{oy + 44}">Front row: block subsidy in QBQ (linear scale). Back row: QBQ issued by the end of the era, towards the nominal cap.</text>')
    parts.append(f'<text class="em-k" x="{ox}" y="{oy + 62}">Each era is {c["halving_interval"]:,} blocks. The subsidy halves {len(eras) - 1} times and is zero after block {c["last_subsidy_height"]:,}.</text>')
    desc = "; ".join(f"era {r['era']}: {_fmt(r['subsidy'], c)} QBQ per block, {_fmt(r['total'], c)} QBQ issued by its end" for r in rows)
    return (f'<svg class="em-svg" viewBox="0 0 {w} {h}" role="img" aria-labelledby="em-t em-d" focusable="false">'
            f'<title id="em-t">The first {shown} halving eras of QBQ as bars</title><desc id="em-d">{_e(desc)}.</desc>'
            + "".join(parts) + "</svg>")


def _fmt(qubit, c):
    whole, frac = divmod(qubit, c["qubit_per_qbq"])
    f = f"{frac:08d}".rstrip("0")
    return f"{whole:,}" + ("." + f if f else "")
