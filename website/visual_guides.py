"""The illustrated guides share their order across the index, sidebar and SVG plates."""
from html import escape as esc
from math import cos, sin, pi
import json

# Each item has a short sidebar label and a longer title for the article.
PAGES = [
    ("index", "Choose a guide", "QBQ in pictures", "Follow a payment from a receiving address to a confirmed block. Explore wallet security, the supply curve and the two deadlines in a swap."),
    ("updates", "Wallet updates", "Update an installed wallet", "See how a signed update reaches a Windows installation, why a portable build behaves differently and how to check a new version."),
    ("backup", "Wallet recovery", "What a wallet backup restores", "Separate a wallet password from recovery words and contract records. Build a checklist before upgrading or moving to another computer."),
    ("receive", "Receive QBQ", "Receive QBQ and verify a payment", "Follow one incoming payment across three blocks and check the network, address and transaction before treating it as received."),
    ("send", "Send QBQ", "Review and send QBQ", "Read the fee, change and recipient on a payment review. Reconcile every qubit before you sign and locate the result in History."),
    ("qid", "Q-ID cards", "Register a Q-ID and share its card", "See how a commitment becomes a name, which details appear on a payment card and how to verify the current address before paying."),
    ("chrome", "Chrome", "Create and use a Chrome wallet", "Verify the extension, create an encrypted wallet, back up your words and sign a payment. Learn how read-only desktop pairing works."),
    ("talks", "Talks", "Join the QBQ community", "Open the public conversation on the website, create an account, quote messages and mention members. Learn how to sign out safely."),
    ("privacy", "Data sharing", "Where your wallet data goes", "Compare what stays on your computer with what the public explorer, a remote node and the Talks service can learn from your requests."),
    ("console", "Console", "Check a wallet from the console", "Diagnose a missing transaction with read-only wallet commands. Compare height, network and history before taking any further action."),
    ("map", "Network map", "Read the live DNA Map", "Compare connected and observed nodes. Understand country totals, overlapping marks, missing locations and what each pulse means."),
    ("confirmations", "Confirmations", "Count confirmations across a reorganization", "Move between block heights and see a confirmation count change. Follow a short competing chain and check whether a payment survived."),
    ("signatures", "Signature sizes", "See the space taken by two signatures", "Compare key and signature sizes directly from the consensus specification and estimate the authorization bytes in a larger transaction."),
    ("issuance", "Supply curve", "Explore issuance one era at a time", "Move along the halving schedule to see the subsidy and cumulative issuance in each era, including the rounding of fractional qubits."),
    ("mining", "Mining credits", "From a share to a spendable payout", "Trace the reward pool, first credit, queue and payout maturity. See why a miner can be earning credits without a spendable balance."),
    ("bitcoin", "Bitcoin", "Receive and send Bitcoin", "Create a native SegWit receiving address offline, check the provider balance and review a payment. Learn when to use a separate Bitcoin Core wallet."),
    ("swap-funding", "Fund a swap", "Fund a QBQ and Bitcoin swap", "Learn the two funding transactions and six-confirmation checks required before a bilateral test offer can enter the Exchanger."),
    ("swap-claims", "Claim a swap", "Claim both sides of a swap", "See how the BTC claim reveals a secret and how the QBQ buyer can use it on day 49 before the seller refund path opens."),
    ("swap-refunds", "Refunds", "Cancel an offer and track refunds", "Compare the BTC and QBQ refund clocks, see what cancellation changes and identify the chain to check before preparing a refund."),
    ("swap-recovery", "Recover a ticket", "Recover a swap from its ticket", "Use the contract descriptor, funding outputs and spending transaction IDs to rebuild a local swap record after an interruption."),
    ("swap-price", "Reference price", "How the Exchanger calculates the QBQ price", "Work through a five-maker settlement example, the effect of funded quotes and the limit on how far a bid or ask can move the estimate."),
]

def collection(make):
    return dict(id="visual-guides", title="Illustrated guides", icon="layers",
                blurb="Follow the pictures and adjust a chart to try a different example.",
                pages=[make("visual-"+slug, "/docs/visual-guides/"+("" if slug=="index" else slug+"/"),
                            "visual/"+slug+".md", nav, title, title+" | QBQ Visual Guide", desc)
                       for slug, nav, title, desc in PAGES])


def svg_text(x, y, value, size=13, color="#e1e1e6", anchor="start", weight=500):
    return (f'<text x="{x}" y="{y}" fill="{color}" font-size="{size}" font-weight="{weight}" '
            f'text-anchor="{anchor}">{esc(str(value))}</text>')


def rect(x, y, width, height, fill, r=6):
    return f'<rect x="{x}" y="{y}" width="{width}" height="{height}" rx="{r}" fill="{fill}"/>'


def line(x, y, a, b, color="#39393f", width=1):
    return f'<path d="M{x} {y}L{a} {b}" stroke="{color}" stroke-width="{width}" fill="none"/>'


def dot(x, y, r=4, color="#ff5365"):
    return f'<circle cx="{x:.2f}" cy="{y:.2f}" r="{r}" fill="{color}"/>'


RED = "#ff5365"
SILVER = "#e1e1e6"
ROSE = "#ffadbb"
WHITE = "#fffafb"
GRAY = "#bbbcc4"
INK = "#101013"
COLORS = (RED, SILVER, ROSE, WHITE)


def bars(rows, unit):
    high = max(value for _, value in rows)
    p = ""
    for i, (name, value) in enumerate(rows):
        y = 63 + i * 148 / len(rows)
        p += svg_text(22, y, name, 12, WHITE) + svg_text(398, y, f"{value:,} {unit}", 12, COLORS[i], "end", 650)
        p += rect(22, y+8, 376, 9, "#2a2a30", 4) + rect(22, y+8, 376*value/high, 9, COLORS[i], 4)
    return p


def rail(steps):
    p = line(40, 65, 40, 186, "#45454c", 2)
    for i, (event, detail) in enumerate(steps):
        y = 65 + i * 121 / (len(steps)-1)
        p += dot(40, y, 13, "#2d2d33") + dot(40, y, 5, COLORS[i])
        p += svg_text(66, y+4, event, 13, WHITE, weight=650)
        p += svg_text(397, y+4, detail, 12, COLORS[i], "end")
    return p


def network():
    p = ""
    nodes = []
    for i in range(77):
        angle = (i % 32) * pi/16
        r = (60, 82, 100)[i//32]
        if i>=64:
            angle = (i-64)*pi*2/13
        x,y=117+cos(angle)*r,128+sin(angle)*r*.78
        if 32 <= i < 64:
            p+=line(117,128,x,y,"#503139")
        nodes.append(dot(x,y,3.3,RED if i<64 else ROSE))
    p += "".join(nodes)
    p+=dot(117,128,24,"#351a21")+svg_text(117,133,"DNA",12,WHITE,"middle",700)
    for i,(v,label,color) in enumerate([("64","connected",RED),("13","also observed",ROSE),("16","countries",WHITE)]):
        y=87+i*46
        p+=svg_text(230,y,v,23,color,weight=700)+svg_text(271,y-2,label,13,WHITE)
    return p


def market():
    p=line(22,128,398,128,RED,1.4)+line(22,101,398,101,ROSE,1.4)
    for v in range(98,103):
        x=68+(v-98)*71
        y=182-(v-98)*27
        p+=line(x,y,x,190,"#4c4549",2)+dot(x,y,6,RED if v==100 else SILVER)
        p+=svg_text(x,207,chr(65+v-98),11,GRAY,"middle")+svg_text(x,y-12,f"{v/100000:.5f}",12,WHITE,"middle")
    return p


def issuance(c):
    original = c["initial_subsidy"]
    eras = []
    total = 0
    for i in range(original.bit_length()):
        subsidy = original >> i
        total += subsidy*c["halving_interval"]
        whole, fract = divmod(total, c["qubit_per_qbq"])
        sub = f'{subsidy/c["qubit_per_qbq"]:.8f}'.rstrip("0").rstrip(".")
        cumul = f'{whole:,}.{fract:08d}'.rstrip("0").rstrip(".")
        eras.append(f"Era {i+1} · {sub} QBQ per block · {cumul} QBQ issued")
    return eras


def curve(c):
    p = ""
    for i,label in enumerate(("0%","25%","50%","75%","100%")):
        y=184-i*30
        p+=line(65,y,397,y)+svg_text(53,y+4,label,11,GRAY,"end")
    x0,y0=65,184
    for i in range(1,9):
        x,y=65+i*41,64+120/2**i
        bar = 120 / 2**(i - 1)
        p += rect(x-8, 184-bar, 16, bar, SILVER, 1)
        p+=line(x0,y0,x,y,RED,2)+dot(x,y,3)
        p+=svg_text(x,204,str(i),12,GRAY,"middle")
        x0,y0=x,y
    return p


def fork():
    p = ""
    for x,y,a,b in [(76,128,173,83),(76,128,173,168),(173,83,269,83),(173,168,269,168),(269,168,365,168)]:
        p+=line(x,y,a,b,RED if b==168 else "#856068",2)
    for label,x,y,accent in [("8409",62,128,SILVER),("8410",169,83,ROSE),("8411",265,83,ROSE),
                              ("8410",169,168,RED),("8411",265,168,RED),("8412",361,168,RED)]:
        p+=rect(x-34,y-15,68,30,"#29292e")+svg_text(x,y+4,label,12,accent,"middle",700)
    return p+svg_text(170,56,"Prior branch",11,ROSE,"middle")+svg_text(263,210,"Current branch",11,RED,"middle")


def card():
    p = rect(46,52,328,153,"#56232e",13)+rect(59,65,302,127,"#19191d",8)
    p+=svg_text(79,92,"Q-ID   /   PAYMENT CARD",10,RED,weight=700)+svg_text(79,130,"aurora.q",24,WHITE,weight=700)
    p+=svg_text(79,161,"Resolve before sending",12,GRAY)
    # An abstract name emblem. No sample code can be scanned as an address.
    for r in (42,34,26):
        p+=f'<circle cx="305" cy="128" r="{r}" fill="none" stroke="#9d384c"/>'
    p+=svg_text(305,137,"Q",25,RED,"middle",700)
    return p


FLOWS = {
    "index": [("Check the network","Mainnet or Devnet"),("Inspect the destination","Address or Q-ID"),("Review and sign","Check amount and fee"),("Follow the payment","Block confirmations")],
    "updates": [("Check release sources","Current version"),("Verify manifest","Signature + sequence"),("Verify Windows setup","Size + two hashes"),("Install when idle","Verify new version")],
    "backup": [("Wallet file","Password protected"),("Recovery words","Offline copy"),("Contract records","Private backup"),("Restore and verify","Address + history")],
    "receive": [("Block 8,410","1 confirmation"),("Block 8,411","2 confirmations"),("Block 8,412","3 confirmations")],
    "send": [("Input","3.00000000 QBQ"),("To recipient","2.50000000 QBQ"),("Example fee","0.00040000 QBQ"),("Back to you","0.49960000 QBQ")],
    "chrome": [("Verify the ZIP","SHA-256"),("Create wallet","Save 24 word-number pairs"),("Receive QBQ","First address"),("Review and sign","Local key")],
    "talks": [("Website account","Separate password"),("Find a post","Read the chat"),("Reply","Mention a member"),("Sign out","End the session")],
    "privacy": [("Wallet keys","Local computer"),("Address lookup","Public API"),("Direct connection","Peer sees your IP"),("Talks message","Public room")],
    "console": [("getblockchaininfo","Check the network"),("getblockcount","Read the height"),("listtransactions 5","Find a payment"),("gettransaction","Inspect the ID")],
    "mining": [("First credit","Block 10,000"),("Eligible","Block 10,360"),("Payout example","Block 10,367"),("Mature","Block 10,467")],
    "bitcoin": [("Confirm backup","Desktop wallet"),("Add Bitcoin","Mainnet QR"),("Payment","0.00100000 BTC"),("Example fee","0.00000300 BTC")],
    "swap-funding": [("Agree on the ticket","Devnet and Regtest"),("QBQ deposit","1 QBQ"),("Bitcoin deposit","0.00100000 BTC"),("Verify both","6 confirmations each")],
    "swap-claims": [("Test offer opens","T"),("BTC claim cutoff","T + 18 hours"),("Buyer claims QBQ","Day 49"),("Refund can compete","Day 50")],
    "swap-refunds": [("Cancel locally","Locks remain"),("Unclaimed BTC","Refund after 24 h"),("Buyer claim path","QBQ after 49 days"),("Seller refund path","QBQ after 50 days")],
    "swap-recovery": [("Find QBQ deposit","Output 1"),("Find BTC deposit","Output 0"),("Check BTC spend","Claim confirmed"),("Check QBQ deadline","Buyer from day 49")],
}

NOTES = {
    "issuance": "In the first eight eras, gray bars show each subsidy as a percentage of the first. The red line shows the share of the supply cap issued so far.",
    "signatures": "One authorization also contains two framing bytes. Extra inputs, outputs and other transaction fields take additional space.",
    "confirmations": "The two branches share block 8,409. Only the lower branch is active in this example.",
    "swap-price": "BTC per QBQ on private test networks. The red line marks the settlement median of 0.00100 BTC. Funded quotes lift the estimate to 0.00101 BTC, shown in pink.",
    "map": "Each dot represents one observed node. In this example, the observer is connected to 64 nodes in red and has seen 13 more in pink.",
    "qid": "Illustration only. Look up the name again before you use a payment card.",
}


def plate(slug, c):
    number, (_, label, title, _) = next((n, item) for n, item in enumerate(PAGES, 1) if item[0] == slug)
    if slug in FLOWS:
        art = rail(FLOWS[slug])
    elif slug == "signatures":
        art = bars([("Public key bundle", c["key_bundle_bytes"]), ("ML-DSA-87", c["ml_sig_bytes"]),
                    ("SLH-DSA-SHAKE-256s", c["slh_sig_bytes"])], "bytes")
    elif slug == "issuance":
        art = curve(c)
    else:
        art = {"map": network, "qid": card, "confirmations": fork, "swap-price": market}[slug]()
    summary = NOTES.get(slug) or ". ".join(" — ".join(row) for row in FLOWS[slug])
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 420 230" role="img" aria-label="{esc(title)}" '
            f'font-family="Inter,Segoe UI,sans-serif"><title>{esc(title)}</title><desc>{esc(summary)}</desc>'
            + rect(0,0,420,230,INK,13) + svg_text(22,28,label.upper(),11,RED,weight=700)
            + svg_text(398,28,f"QBQ   /   {number:02}",11,GRAY,"end") + line(22,40,398,40) + art + '</svg>')


def choices(slug, c):
    if slug == "issuance":
        return "Choose an era", issuance(c)
    if slug == "signatures":
        return "Number of authorizations", [f'{n} × {c["auth_bytes"]:,} = {n*c["auth_bytes"]:,} bytes' for n in range(1, 11)]
    if slug == "confirmations":
        return "Move the chain tip", [f"Tip {8409+n:,} · {n} confirmation{'s' if n>1 else ''} for a payment in block 8,410" for n in range(1, 13)]
    if slug == "mining":
        return "Blocks waiting in the queue", [f"Wait {n} blocks · Payout at {10360+n:,} · Mature at {10460+n:,}" for n in range(1, 101)]
    return None, []


def render(slug, c):
    caption = f'<figcaption>{esc(NOTES[slug])}</figcaption>' if slug in NOTES else ''
    label, values = choices(slug, c)
    control = ""
    if values:
        data = esc(json.dumps(values, ensure_ascii=False), quote=True)
        control = (f'<div class="guide-control" data-viz-steps="{data}" hidden><label>{esc(label)}'
                   f'<input type="range" min="1" max="{len(values)}" value="1"></label>'
                   f'<output aria-live="polite">{esc(values[0])}</output></div>')
    return f'<figure class="guide-plate">{plate(slug,c)}{control}{caption}</figure>'
