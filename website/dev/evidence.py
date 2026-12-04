"""Fills the generated parts of docs/evidence/website-live-node.md from what was measured.

    python website/dev/evidence.py            while the devnet node still answers (it reads the chain once more)
    python website/dev/evidence.py --stopped  after `livenet.py ctl stop`: writes the section about stopping

The text of the evidence file is hand-written. Only the parts between the markers below come
from here: the summary line, the table of live features (website/dev/shots/live/report.json,
written by live.py), the counts of what is on the chain (read from the node), and the record of
the shutdown. Nothing is invented: a marker whose data is missing stops the script.
"""
import json
import pathlib
import socket
import sys

DEV = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(DEV))

import live          # noqa: E402
import livenet       # noqa: E402

FILE = DEV.parent.parent / "docs" / "evidence" / "website-live-node.md"
REPORT = live.OUT / "report.json"
SHOTS = live.OUT / "report-shots.json"
STATE = live.WORK / "evidence-state.json"


def fill(text, marker, value):
    start, end = f"<!--{marker}-->", f"<!--/{marker}-->"
    if end in text:                         # filled before: replace what is between the markers
        a, b = text.index(start), text.index(end) + len(end)
        return text[:a] + start + value + end + text[b:]
    if start not in text:
        raise SystemExit(f"evidence: the marker {start} is not in {FILE.name}")
    return text.replace(start, start + value + end)


def chain():
    """Counts read from the node itself."""
    _, info = live.api("/v1/info")
    txs = payouts = two = outs = 0
    for h in range(1, info["height"] + 1):
        _, b = live.api(f"/v1/block/{h}")
        payouts += len(b["payouts"])
        for x in b["txs"]:
            txs += 1
            two += x["inputs"] >= 2
            outs += x["outputs"]
    _, names = live.api("/v1/names?limit=200")
    _, netmap = live.api("/v1/netmap")
    _, supply = live.api("/v1/supply")
    return {"height": info["height"], "genesis": info["genesis"], "txs": txs, "two_input": two, "outputs": outs, "payouts": payouts,
            "names_now": [n["name"] + ".q (" + n["state"] + ")" for n in names["names"]], "nodes": len(netmap["nodes"]), "supply": supply}


def cell(s):
    return str(s).replace("|", "\\|").replace("\n", " ")


def main():
    text = FILE.read_text(encoding="utf-8")
    if "--stopped" in sys.argv:
        state = json.loads(STATE.read_text())
        open_ports = []
        for port in range(42700, 42720):
            with socket.socket() as s:
                s.settimeout(0.3)
                if s.connect_ex(("127.0.0.1", port)) == 0:
                    open_ports.append(port)
        exits = state["exits"]
        clean = all(v == 0 for v in exits.values())
        rows = "\n".join(f"| {cell(k.split('@')[0])} | {cell(k.split('@')[1])} | {v} |" for k, v in exits.items())
        value = ("\n" + f"`python website\\dev\\livenet.py ctl stop` wrote the line `stop` to every process it had started. "
                 f"Every stop of the second session, in order (the first session's processes were killed by the fault described above):\n\n"
                 "| Process | Stopped at (local time) | Exit status |\n|---|---|---:|\n" + rows + "\n\n"
                 + ("Every exit status is 0. " if clean else "**Not every exit status is 0.** ")
                 + (f"After it, no port from 42700 to 42719 accepts a connection (each was tried)." if not open_ports
                    else f"**Ports still open: {open_ports}.**")
                 + " The local site servers and the browser belong to `live.py` and end with it. The wallet daemon and the third node of the recordings were "
                   "stopped by `record.py` with the same line (exit status 0, recorded in `website/data/recorded/walletd-stop.txt` and `node-stop.txt`).\n")
        FILE.write_text(fill(text, "STOP", value), encoding="utf-8", newline="\n")
        print("stop section written;", "clean" if clean and not open_ports else "NOT CLEAN", exits, open_ports)
        return
    report = json.loads(REPORT.read_text(encoding="utf-8"))
    extra = json.loads(SHOTS.read_text(encoding="utf-8")) if SHOTS.is_file() else None
    c = chain()
    failed = [f for f in report["features"] if f["result"] != "PASS"]
    summary = (f"{report['passed']} of {report['passed'] + report['failed']} live checks passed against the real node"
               + ("." if not failed else "; failed: " + "; ".join(f["feature"] for f in failed) + ".")
               + f" {report['captures']} screenshots were taken, {report['captures_with_problems']} with a layout or script problem.")
    table = ("\n| # | Feature | Result | What was compared |\n|---:|---|---|---|\n"
             + "\n".join(f"| {i} | {cell(f['feature'])} | {f['result']} | {cell(f['detail'])} |" for i, f in enumerate(report["features"], 1)) + "\n")
    views = sorted({r["file"].split("/")[1] for r in json.loads(REPORT.read_text(encoding="utf-8")).get("capture_problems", [])})
    shots = (f"{report['captures']} captures in the last complete run (every view at 360, 768, 1280 and 1920 px, light and dark), "
             f"{report['captures_with_problems']} with horizontal overflow, a loader that stayed, a script error or a Content-Security-Policy violation"
             + (f"; and {extra['captures']} more of the documentation pages alone in an earlier pass, {extra['captures_with_problems']} with a problem" if extra else "")
             + (". Views with a problem: " + ", ".join(views) if views else ""))
    s = c["supply"]
    chain_text = (f"- mining to an address of the first wallet, and for a few blocks to an address of the wallet daemon: {c['height']} blocks when this was written, "
                  f"{c['payouts']} payouts created by consensus;\n"
                  f"- {c['txs']} transactions in blocks, {c['two_input']} of them with two inputs (two authorizations, about 74 kB), {c['outputs']} outputs in all: "
                  "payments between the wallets, one to two addresses, pre-commitments, registrations and updates of names;\n"
                  f"- names on the chain when this was written: {', '.join(c['names_now']) or 'none active'};\n"
                  f"- the supply invariant at height {s['height']}: {s['issued']:,} = {s['pool']:,} + {s['unpaid_credits']:,} + {s['utxo_total']:,} qubit: "
                  f"{'holds' if s['issued'] == s['pool'] + s['unpaid_credits'] + s['utxo_total'] else 'DOES NOT HOLD'};")
    text = fill(text, "SUMMARY", summary)
    text = fill(text, "FEATURES", table)
    text = fill(text, "SHOTS", shots)
    text = fill(text, "CHAIN", chain_text)
    text = text.replace("<!--HEIGHT-->", str(c["height"])).replace("<!--NODES-->", str(c["nodes"]))
    FILE.write_text(text, encoding="utf-8", newline="\n")
    print(summary)
    print("chain:", c["height"], "blocks,", c["txs"], "transactions,", c["payouts"], "payouts,", c["nodes"], "observed DNA")


if __name__ == "__main__":
    main()
