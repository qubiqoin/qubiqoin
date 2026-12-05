"""Constants of the protocol, read from docs/spec/consensus-v1.md. Python standard library only.

The specification is the source of truth. build.py takes every number it generates (the era
table, the limits, the emission visual) from here, and dev/check.py compares the numbers that
the hand-written documentation quotes with the same values. Nothing in this file is a second
copy of a constant: each value is parsed out of the specification text, and parsing stops
the build if the text no longer has the expected shape.
"""
import pathlib
import re

SPEC = pathlib.Path(__file__).resolve().parent.parent / "docs" / "spec" / "consensus-v1.md"
DECISION_WINDOW = SPEC.parent.parent / "decisions" / "0002-share-window-is-4-blocks.md"
DECISION_DIFFICULTY = SPEC.parent.parent / "decisions" / "0004-difficulty-adjustment.md"
RESEARCH_DIFFICULTY = SPEC.parent.parent / "research" / "difficulty-adjustment.md"


class SpecError(RuntimeError):
    pass


def _int(text):
    return int(text.replace(",", "").replace("_", ""))


def _find(text, pattern, what, group=1):
    m = re.search(pattern, text, re.S)
    if not m:
        raise SpecError(f"consensus-v1.md: cannot find {what}")
    return m.group(group)


def _table_row(text, label):
    m = re.search(r"^\|\s*" + re.escape(label) + r"\s*\|(.+)\|\s*$", text, re.M)
    if not m:
        raise SpecError(f"consensus-v1.md: no table row '{label}'")
    return [c.strip() for c in m.group(1).split("|")]


def load(path=SPEC):
    t = pathlib.Path(path).read_text(encoding="utf-8")
    c = {}
    c["qubit_per_qbq"] = _int(_find(t, r"1 QBQ = ([\d,]+) qubit", "the unit"))
    c["max_supply"] = _int(_find(t, r"MAX_SUPPLY = ([\d,]+)`? qubit", "MAX_SUPPLY"))
    c["initial_subsidy"] = _int(_find(t, r"= ([\d,]+) >> \(\(h - 1\) / [\d,]+\)", "the initial subsidy"))
    c["halving_interval"] = _int(_find(t, r"= [\d,]+ >> \(\(h - 1\) / ([\d,]+)\)", "the halving interval"))
    c["subsidy_eras"] = _int(_find(t, r"if \(h - 1\) / [\d,]+ >= (\d+)", "the era at which the subsidy is zero"))
    c["total_issuance"] = _int(_find(t, r"Total issuance is ([\d,]+) qubit", "the total issuance"))
    c["total_issuance_qbq"] = _find(t, r"Total issuance is [\d,]+ qubit \(([\d,.]+) QBQ\)", "the total issuance in QBQ")
    c["last_subsidy_height"] = _int(_find(t, r"last\s+non-zero subsidy is at height ([\d,]+)", "the last subsidy height"))
    c["key_bundle_bytes"] = _int(_find(t, r"slh_pk \[64\]\s+\((\d+) bytes\)", "the key bundle size"))
    c["ml_pk_bytes"] = _int(_find(t, r"ml_pk \[(\d+)\]", "the ML-DSA public key size"))
    c["slh_pk_bytes"] = _int(_find(t, r"slh_pk \[(\d+)\]", "the SLH-DSA public key size"))
    c["ml_sig_bytes"] = _int(_find(t, r"ml_sig\s+\[(\d+)\]", "the ML-DSA signature size"))
    c["slh_sig_bytes"] = _int(_find(t, r"slh_sig \[(\d+)\]", "the SLH-DSA signature size"))
    c["auth_bytes"] = _int(_find(t, r"occupies exactly ([\d,]+) bytes of witness", "the authorization size"))
    c["max_auths_per_block"] = _int(_find(t, r"at most (\d+) pair\s+verifications per block", "the authorizations per block"))
    c["payments_per_block"] = _int(_find(t, r"(\d+) fit and the \d+th does not", "the measured payments per block"))
    c["header_bytes"] = _int(_find(t, r"Exactly (\d+) bytes\.", "the header size"))
    c["epoch_length"] = _int(_find(t, r"epoch length ([\d,]+) blocks", "the epoch length"))
    c["target_spacing"] = _int(_find(t, r"target spacing `T = (\d+)`", "the target spacing"))
    c.update(_difficulty(t))
    c["share_ratio"] = _int(_find(t, r"max\(1, s\.difficulty / (\d+)\)", "the share ratio"))
    # The share inclusion window (section 8.6, decision 0002): the validity rule is the value, and the sentence
    # that introduces it must name the same number. The upstream value is quoted next to it.
    c["share_window"] = _int(_find(t, r"`s\.height \+ (\d+) > h`", "the share window"))
    c["share_window_prose"] = _int(_find(t, r"the inclusion window is (\d+) blocks", "the sentence that states the share window"))
    c["share_window_upstream"] = _int(_find(t, r"the inclusion window is \d+ blocks\s+where upstream has (\d+)", "the upstream share window"))
    c["future_drift"] = _int(_find(t, r"`timestamp <= now \+ (\d+)`", "the maximum future drift"))
    c["mtp_window"] = _int(_find(t, r"`min\((\d+), len\(history\)\)`", "the median-time window"))
    for key, label in (("block_bytes", "Block bytes"), ("tx_bytes", "Transaction bytes"), ("policy_bytes", "Policy bytes"),
                       ("branches_per_policy", "Branches per policy"), ("keys_per_branch", "Keys per branch"),
                       ("shares_per_block", "Shares per block"), ("payouts_per_block", "Payouts per block"),
                       ("data_bytes", "DATA payload bytes")):
        c[key] = _int(_table_row(t, label)[0])
    lo, hi = _table_row(t, "Name length")[0].split("-")
    c["name_min"], c["name_max"] = int(lo), int(hi)
    nets = ("mainnet", "testnet", "devnet")
    for key, label in (("maturity", "reward maturity (blocks)"), ("payout_interval", "payout interval (blocks)"),
                       ("qid_open", "Q-ID open height"), ("p2p_port", "P2P port"), ("api_port", "API port")):
        c[key] = dict(zip(nets, (_int(x) for x in _table_row(t, label))))
    c["hrp"] = dict(zip(nets, (x.strip("`") for x in _table_row(t, "address HRP"))))
    commit = [x.split("/") for x in _table_row(t, "Q-ID commit age min / max")]
    c["commit_min"] = dict(zip(nets, (_int(x[0]) for x in commit)))
    c["commit_max"] = dict(zip(nets, (_int(x[1]) for x in commit)))
    period = [x.split("/") for x in _table_row(t, "Q-ID period / grace")]
    c["qid_period"] = dict(zip(nets, (_int(x[0]) for x in period)))
    c["qid_grace"] = dict(zip(nets, (_int(x[1]) for x in period)))
    fees = re.findall(r"=\s+(\d+) QBQ\s+name length (\d)", t)
    if len(fees) != 3:
        raise SpecError("consensus-v1.md: cannot find the three name fees")
    c["name_fee_qbq"] = {int(n): int(f) for f, n in fees}
    c["status"] = _find(t, r"Status: \*\*([^*]+)\*\*", "the status line").strip().rstrip(".")
    _self_check(c)
    return c


EMA_FORMULA = r"ceil\(\s*D\s*\*\s*([\d,]+)\s*/\s*\(\s*([\d,]+)\s*\+\s*s\s*\)\s*\)"


def _ema(text, where):
    """N, T and the two constants of the relative exponential moving average, from a text that states it."""
    f = re.search(EMA_FORMULA, text)
    if not f:
        raise SpecError(f"cannot find the difficulty formula in {where}")
    num_, den = (_int(x) for x in f.groups())
    n = _int(_find(text, r"`N = (\d+)`", f"N in {where}"))
    tt = _int(_find(text, r"`T = (\d+)`", f"T in {where}"))
    if num_ != n * tt or den != (n - 1) * tt:
        raise SpecError(f"{where}: the difficulty formula ({num_}, {den}) does not follow from N = {n} and T = {tt}")
    return {"difficulty_n": n, "difficulty_t": tt, "difficulty_num": num_, "difficulty_den": den}


def _difficulty(t):
    """The difficulty rule of section 8.4, as the pages quote it.

    The pages describe the per-block relative exponential moving average of decision 0004 (N = 60, T = 60), which
    replaces LWMA-1 with its 360-second clamp (audit finding QBQ-C-2). When section 8.4 states that rule, its N and T
    are read from the specification and checked; the LWMA constants are not read. While section 8.4 still states
    LWMA-1, its old constants are still parsed (lwma_window), so that a section 8.4 in neither form stops the build,
    and the quoted N and T come from the decision record, with difficulty_source saying so: dev/check.py prints that
    the specification has not caught up. Nothing is silently skipped."""
    m = re.search(r"^### 8\.4 Difficulty\n(.*?)(?=^### )", t, re.S | re.M)
    if not m:
        raise SpecError("consensus-v1.md: no section 8.4 Difficulty")
    sec = m.group(1)
    if re.search(EMA_FORMULA, sec):
        out = _ema(sec, "consensus-v1.md section 8.4")
        out.update(difficulty_rule="ema", difficulty_source="spec", lwma_window=None,
                   difficulty_status="Specified in section 8.4 of the draft consensus specification, with the timestamp rule of section 8.2.")
        return out
    if "LWMA" in sec:
        out = {"difficulty_rule": "lwma", "lwma_window": _int(_find(sec, r"window `N = (\d+)`", "the LWMA window of section 8.4"))}
        dec = pathlib.Path(DECISION_DIFFICULTY).read_text(encoding="utf-8")
        out.update(_ema(dec, "decision 0004"))
        out["difficulty_source"] = "decision 0004"
        out["difficulty_status"] = ("The rule of decision 0004. Section 8.4 of the draft consensus specification is being rewritten to it; "
                                    "until that is done, the rendered specification still shows the LWMA-1 rule it replaces.")
        return out
    raise SpecError("consensus-v1.md section 8.4 states neither LWMA-1 nor the moving average of decision 0004: update website/specdata.py")


def difficulty_measurements(path=RESEARCH_DIFFICULTY):
    """The simulated figures of the research report's summary that the pages quote, each read from the summary text
    as 'mean [low, high]'. They come from a simulator, not from a live network, and the pages say so."""
    t = pathlib.Path(path).read_text(encoding="utf-8")
    m = re.search(r"^## Summary in one minute\n(.*?)(?=^## )", t, re.S | re.M)
    if not m:
        raise SpecError("research/difficulty-adjustment.md: no summary")
    s = re.sub(r"\s+", " ", m.group(1))
    iv = r"([\d.]+) \[[\d.]+, [\d.]+\]"

    def get(pattern, what):
        x = re.search(pattern, s)
        if not x:
            raise SpecError(f"research/difficulty-adjustment.md summary: cannot find {what}")
        return x.groups()

    peak_now, = get(r"leaves the difficulty at " + iv + r" times the honest level", "the backdating peak under the present rule")
    hours_now, = get(r"the next 90 blocks then take " + iv + r" hours", "the recovery under the present rule")
    hours_a, = get(r"brings the three cases of point 1 to " + iv, "the recovery under proposal A")
    peak90_a, peak90_now = get(r"the peak is " + iv + r" times what the hashrate justifies \(today: " + iv + r"\)", "the 90 % peak")
    gain_a, = get(r"best strategy found makes blocks come " + iv + r" percent faster", "the best timestamp gain")
    drop_a, drop_now = get(r"lost 99\.9 % of its hashrate needs " + iv + r" hours for the next 90 blocks \(today " + iv + r"\)", "the 99.9 % drop")
    return {"peak_now": peak_now, "hours_now": hours_now, "hours_a": hours_a, "peak90_a": peak90_a, "peak90_now": peak90_now,
            "gain_a": gain_a, "drop_a": drop_a, "drop_now": drop_now}


def subsidy(c, height):
    """Block subsidy in qubit (section 10)."""
    if height < 1:
        return 0
    era = (height - 1) // c["halving_interval"]
    return 0 if era >= c["subsidy_eras"] else c["initial_subsidy"] >> era


def eras(c):
    """Every era with a non-zero subsidy: (era, first height, last height, subsidy, issued in the era, issued so far)."""
    out, total, era = [], 0, 0
    while True:
        s = c["initial_subsidy"] >> era
        if s == 0 or era >= c["subsidy_eras"]:
            break
        first = era * c["halving_interval"] + 1
        last = (era + 1) * c["halving_interval"]
        issued = s * c["halving_interval"]
        total += issued
        out.append({"era": era, "first": first, "last": last, "subsidy": s, "issued": issued, "total": total})
        era += 1
    return out


def qbq(qubit, c, trim=True):
    """An exact decimal rendering of an amount in qubit."""
    whole, frac = divmod(qubit, c["qubit_per_qbq"])
    f = f"{frac:08d}"
    if trim:
        f = f.rstrip("0")
    return f"{whole:,}" + ("." + f if f else "")


def _self_check(c):
    """The specification must agree with itself; a disagreement stops the build."""
    table = eras(c)
    if table[-1]["total"] != c["total_issuance"]:
        raise SpecError("the emission schedule does not add up to the stated total issuance")
    if table[-1]["last"] != c["last_subsidy_height"]:
        raise SpecError("the last subsidy height does not follow from the schedule")
    if qbq(c["total_issuance"], c) != c["total_issuance_qbq"]:
        raise SpecError("the total issuance in QBQ does not match the total in qubit")
    if 2 + c["key_bundle_bytes"] + c["ml_sig_bytes"] + c["slh_sig_bytes"] != c["auth_bytes"]:
        raise SpecError("the authorization size is not key_index + flag + key bundle + both signatures")
    if 1 + c["ml_pk_bytes"] + c["slh_pk_bytes"] != c["key_bundle_bytes"]:
        raise SpecError("the key bundle size is not profile + both public keys")
    if c["block_bytes"] // c["auth_bytes"] != c["max_auths_per_block"]:
        raise SpecError("the authorizations per block do not follow from the block size")
    if c["total_issuance"] >= c["max_supply"]:
        raise SpecError("total issuance is not below MAX_SUPPLY")
    if c["share_window_prose"] != c["share_window"]:
        raise SpecError("section 8.6 states one share window in words and another in the validity rule")
    if not 1 <= c["share_window"] < c["share_window_upstream"]:
        raise SpecError("the share window is not shorter than the upstream window it replaces")
    if c["difficulty_t"] != c["target_spacing"]:
        raise SpecError(f"the difficulty rule's T = {c['difficulty_t']} is not the target spacing {c['target_spacing']}")


def reward_measurements(path=DECISION_WINDOW, window=None):
    """The measured reward-timing figures of decision 0002, as the pages quote them. Each value is read from the
    decision record (the table of best attacks per window and the list of consequences); none is typed here.

    advantage_pct         best attack found with QUBIQOIN's window, in percent above a proportional share, as (low, high)
    upstream_pct          the same with the upstream window
    window, upstream      the two windows the table was read for
    slow_link_seconds, slow_link_loss_pct, very_slow_link_seconds, very_slow_link_loss_pct
                          what a miner whose connection lags loses with QUBIQOIN's window"""
    t = pathlib.Path(path).read_text(encoding="utf-8")
    c = load()
    window = window or c["share_window"]
    upstream = c["share_window_upstream"]
    stated = _int(_find(t, r"`SHARE_WINDOW = (\d+)`", "SHARE_WINDOW in decision 0002"))
    if stated != window:
        raise SpecError(f"decision 0002 sets SHARE_WINDOW = {stated}, the specification says {window}")

    def row(w):
        m = re.search(r"^\|\s*" + str(w) + r"(?: \([^)]*\))?\s*\|\s*([\d.]+)\s*\|\s*([\d.]+)\s*\|", t, re.M)
        if not m:
            raise SpecError(f"decision 0002 has no measurement row for a window of {w}")
        pct = sorted(round((float(x) - 1) * 100) for x in m.groups())
        return pct[0], pct[1]

    slow = re.search(r"connection is (\d+) seconds behind loses about (\d+)% of income; at\s+(\d+) seconds behind, (\d+)%", t)
    if not slow:
        raise SpecError("decision 0002: cannot find what a slow connection loses")
    return {"window": window, "upstream": upstream, "advantage_pct": row(window), "upstream_pct": row(upstream),
            "slow_link_seconds": int(slow.group(1)), "slow_link_loss_pct": int(slow.group(2)),
            "very_slow_link_seconds": int(slow.group(3)), "very_slow_link_loss_pct": int(slow.group(4))}


if __name__ == "__main__":
    import json
    print(json.dumps(load(), indent=1))
    print(json.dumps(reward_measurements(), indent=1))
    print(json.dumps(difficulty_measurements(), indent=1))
