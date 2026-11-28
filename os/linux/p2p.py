"""Collaudo di scoperta mDNS, recupero della catena e replica fra due VM."""

import argparse
import gzip
import http.client
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory
from time import monotonic, sleep
from urllib.parse import quote

from checks import (
    AUTHORITY, ERRORS, HERE, RUNS, TARGET, Failure, available_port, dump_log, genesis,
    get_json, outcome, request, require, valid_hash, vm, vm_files_available, vm_options,
    wait_ready,
)
from sign_transfer import sign_transfer


FOLLOWER = "follower"
IPS = ("10.10.0.1", "10.10.0.2")
MACS = ("52:54:00:10:00:01", "52:54:00:10:00:02")
FIXTURE = TARGET / "debug/examples/os_fixture"
DISCOVERY = re.compile(r"peer scoperto: (\S+) su /ip4/([^/]+)/tcp/\d+")
PEER_ID = re.compile(r'Local peer id: PeerId\("([^"\s]+)"\)')


def prepare_guests(args, work):
    boots = [work / role for role in ("A", "B")]
    states = [boot / "run/blockrock" for boot in boots]
    for state, name, ip in zip(states, (AUTHORITY, FOLLOWER), IPS):
        state.mkdir(parents=True, mode=0o700)
        (state / "vm.env").write_text(f"AUTHORITY_NAME={name}\nP2P_ADDRESS={ip}/24\n")

    public_key = subprocess.check_output([FIXTURE, *states], text=True).strip()
    require(valid_hash(public_key), "chiave pubblica PoA della fixture non valida")

    guests = []
    for boot, state in zip(boots, states):
        entries = ["run/blockrock", *(str(path.relative_to(boot)) for path in sorted(state.iterdir()))]
        overlay = subprocess.check_output(
            ["cpio", "--quiet", "-o", "--format=newc", "--owner=0:0"],
            input=("\n".join(entries) + "\n").encode(), cwd=boot,
        )
        image = boot / "initramfs.cpio.gz"
        with image.open("wb") as archive, args.initramfs.open("rb") as base:
            shutil.copyfileobj(base, archive)
            archive.write(gzip.compress(overlay, mtime=0))
        guests.append(argparse.Namespace(accel=args.accel, kernel=args.kernel, initramfs=image))
    return boots, guests, public_key


def wait_blocks(guest, count, started, limit):
    process, _, port = guest
    deadline = started + limit
    while (remaining := deadline - monotonic()) > 0:
        require(process.poll() is None, f"QEMU uscito con stato {process.returncode}")
        try:
            status, data = request(port, "/blocks", timeout=min(0.4, remaining))
        except (OSError, http.client.HTTPException):
            sleep(0.05)
            continue
        require(status == 200, f"/blocks: HTTP {status}, risposta {data!r}")
        blocks = json.loads(data)
        require(len(blocks) <= count, f"attesi {count} blocchi, trovati {len(blocks)}")
        elapsed = monotonic() - started
        if len(blocks) == count and elapsed <= limit:
            return blocks, elapsed
        sleep(0.05)
    raise Failure(f"porta REST {port}: {count} blocchi non osservati entro {limit} s")


def check_block(block, previous, transfer, txid):
    require(
        block["index"] == previous["index"] + 1 and block["previous_hash"] == previous["hash"]
        and block["authority"] == AUTHORITY and valid_hash(block["hash"])
        and len(block["authority_signature"] or []) == 64,
        f"blocco PoA inatteso: indice {block['index']}, autorità {block['authority']}",
    )
    require(len(block["transactions"]) == 1, "attesa una sola transazione per blocco")
    tx = block["transactions"][0]
    require(tx["id"] == txid and bytes(tx["signature"] or []).hex() == transfer["signature"],
            f"ID o firma inattesi nel blocco {block['index']}")
    for field in ("sender", "receiver", "amount", "nonce"):
        require(tx[field] == transfer[field], f"campo {field} inatteso nella transazione {txid}")


def submit(author, transfer, txid):
    started = monotonic()
    accepted = get_json(author[2], "/transactions", transfer)
    require(accepted["id"] == txid, f"ID REST inatteso: {accepted!r}")
    return started


def accounts(port):
    balances = get_json(port, "/balances")
    names = {name for name, _ in balances} | {AUTHORITY}
    return balances, {name: get_json(port, f"/accounts/{quote(name, safe='')}")
                      for name in sorted(names)}


def check_final(author, follower, history, relayed, registration, public_key):
    require(get_json(author[2], "/blocks") == relayed, "catene finali A e B diverse")
    require(relayed[:-1] == history, "la replica ha modificato i blocchi preesistenti")
    first = accounts(author[2])
    require(first == accounts(follower[2]), "saldi, nonce o chiavi pubbliche diversi su A e B")
    _, state = first
    alice, bob = state["Alice"], state["Bob"]
    require((alice["balance"], alice["next_nonce"]) == (79, 3), f"conto Alice inatteso: {alice}")
    require((bob["balance"], bob["next_nonce"]) == (71, 0), f"conto Bob inatteso: {bob}")
    require(alice["public_key"] == registration["public_key"], "chiave di Alice cambiata")
    require(state[AUTHORITY]["public_key"] == public_key, "chiave pubblica PoA cambiata")
    ids = [tx["id"] for block in relayed for tx in block["transactions"]]
    require(len(ids) == len(set(ids)) == 3, "le tre transazioni devono comparire una volta ciascuna")
    print("  hash A = B: " + " ".join(block["hash"] for block in relayed), flush=True)
    print("  saldo/nonce A = B: Alice 79/3, Bob 71/0; tre transazioni distinte", flush=True)


def check_logs(log_a, log_b):
    output_a, output_b = (log.read_text(errors="replace") for log in (log_a, log_b))
    peer_a, peer_b = (PEER_ID.search(output) for output in (output_a, output_b))
    require(peer_a and peer_b, "identità libp2p mancanti sulle seriali")
    a, b = peer_a[1], peer_b[1]
    require((a, IPS[0]) in DISCOVERY.findall(output_b) or (b, IPS[1]) in DISCOVERY.findall(output_a),
            "scoperta mDNS non osservata sul link privato")
    require(f"catena adottata da {a}: 3 blocchi" in output_b, "adozione via GetChain assente su B")
    require(f"blocco 3 accettato da {a}" in output_b, "annuncio NewBlock da A assente su B")
    require(f"'{FOLLOWER}' non e' fra le autorita'" in output_b and " sigillato " not in output_b,
            "la seriale non conferma che B si è avviato come seguace e non ha sigillato")
    print("  seriali: mDNS sul link privato, GetChain e NewBlock da A, B senza sigilli", flush=True)


def p2p_run(args, work):
    (boot_a, boot_b), (args_a, args_b), public_key = prepare_guests(args, work)
    log_a, log_b = (boot / "console.log" for boot in (boot_a, boot_b))
    link_port = available_port()
    signed = [sign_transfer(work, nonce) for nonce in range(3)]
    registration = signed[0][0]
    require(all(item[0] == registration for item in signed), "chiave di Alice cambiata tra i nonce")

    with vm(args_a, boot_a, log_a, peer_link=("listen", link_port, MACS[0])) as author:
        process, started, port = author
        history = wait_ready(process, port, started, 30, 30, 1)
        require(get_json(port, f"/accounts/{AUTHORITY}")["public_key"] == public_key,
                "A ha caricato una chiave PoA diversa dalla fixture")
        registered = get_json(port, "/accounts", registration)
        require(registered["public_key"] == registration["public_key"], "registrazione Alice fallita")
        for index, (_, transfer, txid) in enumerate(signed[:2], start=1):
            started = submit(author, transfer, txid)
            blocks, elapsed = wait_blocks(author, index + 1, started, 20)
            require(blocks[:-1] == history, "A ha modificato i blocchi preesistenti")
            check_block(blocks[-1], history[-1], transfer, txid)
            history = blocks
            print(f"  A ha confermato nonce {transfer['nonce']} in {elapsed:.3f} s", flush=True)

        with vm(args_b, boot_b, log_b, peer_link=("connect", link_port, MACS[1])) as follower:
            synced, elapsed = wait_blocks(follower, 3, follower[1], 30)
            require(synced == history, "B ha recuperato una catena diversa dallo storico di A")
            print(f"  B ha recuperato la catena in {elapsed:.3f} s dal lancio (limite 30 s)", flush=True)

            _, transfer, txid = signed[2]
            started = submit(author, transfer, txid)
            relayed, elapsed = wait_blocks(follower, 4, started, 15)
            check_block(relayed[-1], history[-1], transfer, txid)
            print(f"  B ha ricevuto il nonce 2 in {elapsed:.3f} s dall'invio REST (limite 15 s)", flush=True)
            check_final(author, follower, history, relayed, registration, public_key)
    check_logs(log_a, log_b)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    vm_options(parser)
    args = parser.parse_args()
    label = f"P2P {args.accel}"
    if not vm_files_available(args):
        return outcome(label, 0)
    try:
        subprocess.run(
            ["cargo", "build", "--offline", "--locked", "-p", "blockrock-core-lib",
             "--example", "os_fixture"],
            cwd=HERE.parent.parent, env=os.environ | {"CARGO_TARGET_DIR": str(TARGET)}, check=True,
        )
    except ERRORS as error:
        print(f"  FALLITO: {error}", flush=True)
        return outcome(label, 0)

    passed = 0
    for run in range(1, RUNS + 1):
        print(f"P2P {run}/{RUNS} ({args.accel})", flush=True)
        with TemporaryDirectory(prefix="blockrock-p2p-", dir="/tmp") as directory:
            work = Path(directory)
            try:
                p2p_run(args, work)
                passed += 1
            except ERRORS as error:
                print(f"  FALLITO: {error}", flush=True)
                for role in ("A", "B"):
                    log = work / role / "console.log"
                    if log.is_file():
                        print(f"  Seriale {role}", flush=True)
                        dump_log(log)
    return outcome(label, passed)


if __name__ == "__main__":
    sys.exit(main())
