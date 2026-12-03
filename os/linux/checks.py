"""Collaudi host e VM e funzioni condivise per l'accesso via REST."""

import argparse
from contextlib import contextmanager
import gzip
import hashlib
import http.client
import json
import os
from pathlib import Path
import re
import shutil
import socket
import struct
import subprocess
import sys
from tempfile import TemporaryDirectory
from time import monotonic, sleep

from sign_transfer import public_key, sign_registration, sign_transfer, signing_payload


HERE = Path(__file__).resolve().parent
TARGET = Path(os.environ.get("CARGO_TARGET_DIR", HERE.parent.parent / "target")).resolve()
KERNEL = Path("/boot/vmlinuz-6.12.118+deb13-amd64")
INITRAMFS = TARGET / "blockrock-os/initramfs.cpio.gz"
AUTHORITY = "blockrock"
RUNS = 3
LOG_MARKER = "BLOCKROCK_SHUTDOWN_OK"


class Failure(Exception):
    pass


def require(condition, message):
    if not condition:
        raise Failure(message)


def outcome(label, passed, total=RUNS):
    print(f"ESITO: {label}, {passed} passati/{total - passed} falliti", flush=True)
    return int(passed != total)


def available_port(excluded=None):
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as listener:
        listener.bind(("127.0.0.1", 0))
        port = listener.getsockname()[1]
        if port == excluded:
            return available_port()
        return port


def request(port, path, body=None, timeout=1):
    connection = http.client.HTTPConnection("127.0.0.1", port, timeout=timeout)
    try:
        if body is None:
            connection.request("GET", path, headers={"Accept": "application/json"})
        else:
            connection.request("POST", path, json.dumps(body), {
                "Accept": "application/json",
                "Content-Type": "application/json",
            })
        response = connection.getresponse()
        return response.status, response.read()
    finally:
        connection.close()


def get_json(port, path, body=None):
    status, data = request(port, path, body)
    require(status == 200, f"{path}: HTTP {status}, risposta {data!r}")
    return json.loads(data)


def valid_hash(value):
    return re.fullmatch(r"[0-9a-f]{64}", value or "") is not None


def genesis(blocks):
    first = blocks[0]
    require(
        first["index"] == 0 and first["timestamp"] == 0 and first["previous_hash"] == "0"
        and first["authority"] == AUTHORITY and len(first["transactions"]) == 1
        and first["authority_signature"] is None and valid_hash(first["hash"]),
        f"genesi inattesa: {first!r}",
    )
    record = first["transactions"][0]
    require(
        record["sender"] == record["receiver"] == "Genesis" and record["amount"] == 0
        and record["nonce"] == 0 and record["signature"] is None and valid_hash(record["payload"]),
        f"record di genesi inatteso: {record!r}",
    )
    return first


def verify_genesis(blocks, key, accounts):
    def name(value):
        data = value.encode("utf-8")
        return struct.pack("<Q", len(data)) + data

    encoded = (b"blockrock.genesis.v1" + name(AUTHORITY) + struct.pack("<Q", 1)
               + name(AUTHORITY) + bytes.fromhex(key) + struct.pack("<Q", len(accounts)))
    for account, (public, balance) in sorted(accounts.items()):
        encoded += name(account) + bytes.fromhex(public) + struct.pack("<Q", balance)
    digest = hashlib.sha256(encoded).hexdigest()
    txid = hashlib.sha256(signing_payload("Genesis", "Genesis", 0, 0, digest)).hexdigest()
    preimage = (struct.pack("<IQ", 0, 0) + txid.encode() + b"GenesisGenesis"
                + struct.pack("<QQ", 0, 0) + b"0" + AUTHORITY.encode())
    expected = hashlib.blake2b(preimage).hexdigest()[:64]
    block = genesis(blocks)
    record = block["transactions"][0]
    require((record["payload"], record["id"], block["hash"]) == (digest, txid, expected),
            f"la genesi non corrisponde alla configurazione: {block!r}")
    return block


def authority_key(log):
    match = re.search(rf"autorità PoA {AUTHORITY}: ([0-9a-f]{{64}})",
                      log.read_text(errors="replace"))
    require(match, "chiave pubblica PoA assente sulla seriale")
    return match[1]


def fixture_accounts(work):
    return {"Alice": (public_key(work, "alice"), 100), "Bob": (public_key(work, "bob"), 50)}


def allocation_env(accounts):
    entries = ",".join(f"{account}:{key}:{amount}" for account, (key, amount) in accounts.items())
    return f"GENESIS_ACCOUNTS={entries}\nREGISTRATION_POLICY=open\n"


def append_overlay(args, boot):
    state = boot / "run/blockrock"
    entries = ["run/blockrock", *(str(path.relative_to(boot)) for path in sorted(state.iterdir()))]
    overlay = subprocess.check_output(
        ["cpio", "--quiet", "-o", "--format=newc", "--owner=0:0"],
        input=("\n".join(entries) + "\n").encode(), cwd=boot,
    )
    image = boot / "initramfs.cpio.gz"
    with image.open("wb") as archive, args.initramfs.open("rb") as base:
        shutil.copyfileobj(base, archive)
        archive.write(gzip.compress(overlay, mtime=0))
    return argparse.Namespace(accel=args.accel, kernel=args.kernel, initramfs=image)


def verify_initial_accounts(port, accounts, work):
    for name, (key, amount) in accounts.items():
        state = get_json(port, f"/accounts/{name}")
        require((state["public_key"], state["balance"], state["next_nonce"]) == (key, amount, 0),
                f"conto di genesi inatteso: {state}")
    attempt = sign_registration(work, "Alice", "intruder")
    status, data = request(port, "/accounts", attempt)
    require(status == 409, f"registrazione concorrente su Alice: HTTP {status}, risposta {data!r}")
    require(get_json(port, "/accounts/Alice")["public_key"] == accounts["Alice"][0],
            "chiave di Alice cambiata dopo la registrazione concorrente")


def wait_ready(process, port, started, limit, observation, count):
    deadline = started + observation
    health_time = None
    while monotonic() < deadline and process.poll() is None:
        timeout = min(0.4, max(0.01, deadline - monotonic()))
        try:
            if health_time is None:
                status, data = request(port, "/health", timeout=timeout)
                require(status == 200 and data == b"OK", f"/health: HTTP {status}, {data!r}")
                health_time = monotonic() - started
                print(f"  /health HTTP 200 in {health_time:.3f} s", flush=True)

            status, data = request(port, "/blocks", timeout=timeout)
            require(status == 200, f"/blocks: HTTP {status}, {data!r}")
        except (OSError, http.client.HTTPException):
            sleep(0.05)
            continue

        blocks = json.loads(data)
        elapsed = monotonic() - started
        print(f"  /blocks in {elapsed:.3f} s, {len(blocks)} blocchi", flush=True)
        require(len(blocks) == count, f"attesi {count} blocchi, trovati {len(blocks)}")
        genesis(blocks)
        require(elapsed <= limit, f"tempo {elapsed:.3f} s oltre il limite di {limit} s")
        require(process.poll() is None, f"processo uscito con stato {process.returncode}")
        return blocks
    require(process.poll() is None, f"processo uscito con stato {process.returncode}")
    raise Failure(f"risposte REST non completate dopo {monotonic() - started:.3f} s")


def dump_log(log):
    if log.is_file():
        lines = log.read_text(errors="replace").splitlines()
        if lines:
            print("\n".join(lines[-45:]), flush=True)


@contextmanager
def launch(command, work, log, env=None):
    with log.open("w") as output:
        started = monotonic()
        process = subprocess.Popen(
            command, cwd=work, env=env, stdin=subprocess.DEVNULL,
            stdout=output, stderr=subprocess.STDOUT,
        )
    try:
        yield process, started
    finally:
        if process.poll() is None:
            process.terminate()
            try:
                process.wait(timeout=3)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()


def host():
    # gRPC e libp2p ascoltano su wildcard. La sola interfaccia del namespace è lo.
    isolated = subprocess.run(
        ["unshare", "--user", "--map-root-user", "--net",
         sys.executable, "-B", __file__, "host-in-netns"],
        stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
    )
    print(isolated.stdout, end="", flush=True)
    if not any(line.startswith("ESITO:") for line in isolated.stdout.splitlines()):
        return outcome("baseline host", 0)
    return isolated.returncode


def host_in_netns():
    setup = subprocess.run(["ip", "link", "set", "lo", "up"])
    if setup.returncode:
        print("Impossibile configurare la loopback del namespace host.", flush=True)
        return outcome("baseline host", 0)

    passed = 0
    roots = set()
    for run in range(1, RUNS + 1):
        print(f"Host {run}/{RUNS}", flush=True)
        with TemporaryDirectory(prefix="blockrock-host-", dir="/tmp") as directory:
            work = Path(directory)
            log = work / "node.log"
            (work / ".env").touch()
            try:
                port = available_port()
                env = {
                    "PATH": os.defpath, "TRONGRIDAPIKEY": "test-only",
                    "TRON_ADDRESS": "test-only", "AUTHORITY_NAME": AUTHORITY,
                    "CHAIN_PATH": str(work / "chain.json"),
                    "AUTHORITY_KEY_PATH": str(work / "authority.key"), "GRPC_PORT": "0",
                    "ROCKET_ADDRESS": "127.0.0.1", "ROCKET_PORT": str(port),
                    "ROCKET_CLI_COLORS": "false",
                    "ROCKET_SHUTDOWN": "{ctrlc=false,signals=[],grace=2,mercy=3}",
                }
                with launch([TARGET / "release/node"], work, log, env) as (process, started):
                    blocks = wait_ready(process, port, started, 10, 10, 1)
                    root = verify_genesis(blocks, authority_key(log), {})["hash"]
                    require(root not in roots, "genesi riusata con una chiave PoA effimera")
                    roots.add(root)
                    require(get_json(port, "/balances") == [], "genesi di default con conti")
                    process.terminate()
                    require(process.wait(timeout=10) == 0, "SIGTERM: uscita del nodo non pulita")
                    require("nodo arrestato" in log.read_text(), "manca la conferma del nodo")
                print(f"  genesi {root}, SIGTERM e uscita 0", flush=True)
                passed += 1
            except ERRORS as error:
                print(f"  FALLITO: {error}", flush=True)
                dump_log(log)
    return outcome("baseline host", passed)


@contextmanager
def vm(args, work, log, disk=None, *, peer_link=None):
    port = available_port(excluded=peer_link[1] if peer_link else None)
    control = work / "power.in"
    for fifo in (control, work / "power.out"):
        os.mkfifo(fifo, 0o600)
    cmdline = "console=ttyS0 rdinit=/init quiet"
    command = [
        "qemu-system-x86_64", "-accel", args.accel, "-smp", "1", "-m", "256M",
        "-display", "none", "-monitor", "none", "-no-reboot",
        "-kernel", args.kernel, "-initrd", args.initramfs,
        "-serial", "stdio", "-serial", f"pipe:{work / 'power'}",
        "-netdev", f"user,id=lan,restrict=on,hostfwd=tcp:127.0.0.1:{port}-:8000",
        "-device", "virtio-net-pci,netdev=lan",
    ]
    if disk is not None:
        cmdline += " blockrock.disk=1"
        command += ["-drive", f"file={disk},if=virtio,format=raw"]
    if peer_link is not None:
        endpoint, link_port, mac = peer_link
        command += [
            "-netdev", f"socket,id=p2p,{endpoint}=127.0.0.1:{link_port}",
            "-device", f"virtio-net-pci,netdev=p2p,mac={mac}",
        ]
    command += ["-append", cmdline]
    with launch(command, work, log) as (process, started):
        try:
            yield process, started, port
        except ERRORS:
            if process.poll() is None:
                try:
                    shutdown_vm(process, control, log)
                except ERRORS as error:
                    print(f"  arresto guest fallito: {error}", flush=True)
            raise
        else:
            shutdown_vm(process, control, log)


def shutdown_vm(process, control, log):
    with os.fdopen(os.open(control, os.O_WRONLY | os.O_NONBLOCK), "wb") as channel:
        channel.write(b"poweroff\n")
    status = process.wait(timeout=15)
    output = log.read_text(errors="replace")
    require(
        status == 0 and LOG_MARKER in output.splitlines() and "nodo arrestato" in output,
        f"arresto VM senza conferma di SIGTERM, attesa e sync (QEMU={status})",
    )
    print("  arresto guest confermato", flush=True)


def ready_vm(args, process, port, started, count):
    # Con TCG si prende nota anche di risposte tardive. Il budget resta 30 s.
    return wait_ready(process, port, started, 30, 90 if args.accel == "tcg" else 30, count)


def direct(args):
    passed = 0
    roots = set()
    for run in range(1, RUNS + 1):
        print(f"RAM {run}/{RUNS} ({args.accel}, limite 30 s)", flush=True)
        with TemporaryDirectory(prefix="blockrock-vm-", dir="/tmp") as directory:
            work = Path(directory)
            log = work / "console.log"
            try:
                with vm(args, work, log) as (process, started, port):
                    blocks = ready_vm(args, process, port, started, 1)
                    root = verify_genesis(blocks, authority_key(log), {})["hash"]
                    require(root not in roots, "genesi riusata con una chiave PoA effimera")
                    roots.add(root)
                    require(get_json(port, "/balances") == [], "genesi di default con conti")
                    print(f"  genesi {root}", flush=True)
                passed += 1
            except ERRORS as error:
                print(f"  FALLITO: {error}", flush=True)
                dump_log(log)
    return outcome(f"boot RAM {args.accel}", passed)


def snapshot(port, blocks, accounts, key, submitted, txid):
    require(len(blocks) == 2, "attesi genesi e un solo blocco firmato")
    first = verify_genesis(blocks, key, accounts)
    tip = blocks[1]
    require(
        tip["index"] == 1 and tip["previous_hash"] == first["hash"]
        and tip["authority"] == AUTHORITY and valid_hash(tip["hash"])
        and len(tip["authority_signature"] or []) == 64,
        "punta PoA inattesa",
    )
    require(len(tip["transactions"]) == 1, "il blocco deve contenere una sola transazione")
    tx = tip["transactions"][0]
    require(tx["id"] == txid, "ID della transazione confermata diverso dall'invio")
    require(bytes(tx["signature"] or []).hex() == submitted["signature"], "firma cambiata")
    for field in ("sender", "receiver", "amount", "nonce"):
        require(tx[field] == submitted[field], f"transazione confermata: campo {field} cambiato")

    alice = get_json(port, "/accounts/Alice")
    bob = get_json(port, "/accounts/Bob")
    require(alice["balance"] == 93 and alice["next_nonce"] == 1, f"conto Alice inatteso: {alice}")
    require(bob["balance"] == 57 and bob["next_nonce"] == 0, f"conto Bob inatteso: {bob}")
    require(alice["public_key"] == accounts["Alice"][0] and bob["public_key"] == accounts["Bob"][0],
            "chiavi dei conti cambiate")
    print(f"  punta {tip['index']} {tip['hash']}, tx {txid}", flush=True)
    print(f"  saldo/nonce Alice {alice['balance']}/{alice['next_nonce']}, "
          f"Bob {bob['balance']}/{bob['next_nonce']}, PoA {key}", flush=True)
    return (blocks, alice, bob, key)


def submit_transfer(port, work):
    submitted, txid = sign_transfer(work, 0)
    accepted = get_json(port, "/transactions", submitted)
    require(accepted["id"] == txid, f"ID REST inatteso: {accepted!r}")
    started = monotonic()
    while monotonic() < started + 20:
        blocks = get_json(port, "/blocks")
        if len(blocks) != 1:
            print(f"  conferma transazione in {monotonic() - started:.3f} s dall'accettazione",
                  flush=True)
            return blocks, submitted, txid
        sleep(0.25)
    raise Failure("transazione non confermata entro 20 s dall'accettazione")


def reboot(args):
    passed = 0
    with TemporaryDirectory(prefix="blockrock-reboot-", dir="/tmp") as directory:
        work = Path(directory)
        disk = work / "data.raw"
        try:
            accounts = fixture_accounts(work)
            overlay = work / "overlay"
            state = overlay / "run/blockrock"
            state.mkdir(parents=True, mode=0o700)
            (state / "vm.env").write_text(allocation_env(accounts))
            guest = append_overlay(args, overlay)
            subprocess.run(["bash", HERE / "mkdata.sh", disk], check=True)
        except ERRORS as error:
            print(f"  FALLITO: {error}", flush=True)
            return outcome(f"persistenza {args.accel}", 0)
        for run in range(RUNS):
            title = "avvio iniziale" if run == 0 else f"riavvio {run}/2"
            print(f"Disco {title} ({args.accel})", flush=True)
            boot = work / f"boot-{run}"
            boot.mkdir()
            log = boot / "console.log"
            try:
                with vm(guest, boot, log, disk) as (process, started, port):
                    blocks = ready_vm(args, process, port, started, 1 if run == 0 else 2)
                    key = authority_key(log)
                    if run == 0:
                        verify_genesis(blocks, key, accounts)
                        verify_initial_accounts(port, accounts, work)
                        blocks, submitted, txid = submit_transfer(port, work)
                    state = snapshot(port, blocks, accounts, key, submitted, txid)
                    if run == 0:
                        reference = state
                    else:
                        require(state == reference, "stato diverso da prima dell'arresto")
                passed += 1
            except ERRORS as error:
                print(f"  FALLITO: {error}", flush=True)
                dump_log(log)
                if run < 2:
                    print(f"  riavvii successivi non eseguiti: {2 - run}", flush=True)
                break
    return outcome(f"persistenza {args.accel}", passed)


ERRORS = (Failure, OSError, ValueError, TypeError, KeyError, http.client.HTTPException,
          subprocess.SubprocessError)


def vm_options(parser):
    parser.add_argument("--accel", choices=("tcg", "kvm"), default="tcg")
    parser.add_argument("--kernel", type=Path, default=KERNEL)
    parser.add_argument("--initramfs", type=Path, default=INITRAMFS)


def vm_files_available(args):
    args.kernel = args.kernel.resolve()
    args.initramfs = args.initramfs.resolve()
    for path in (args.kernel, args.initramfs):
        if not path.is_file() or not os.access(path, os.R_OK):
            print(f"File richiesto non leggibile: {path}", flush=True)
            return False
    return True


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("mode", choices=("host", "host-in-netns", "direct", "reboot"))
    vm_options(parser)
    args = parser.parse_args()
    if args.mode == "host-in-netns":
        return host_in_netns()
    if args.mode == "host":
        try:
            return host()
        except OSError as error:
            print(f"  FALLITO: {error}", flush=True)
            return outcome("baseline host", 0)

    label = "boot RAM" if args.mode == "direct" else "persistenza"
    if not vm_files_available(args):
        return outcome(f"{label} {args.accel}", 0)
    return direct(args) if args.mode == "direct" else reboot(args)


if __name__ == "__main__":
    sys.exit(main())
