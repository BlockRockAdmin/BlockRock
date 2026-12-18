"""Collaudo su rete vera: autorità su una macchina remota, seguace su questa.

Le due macchine devono stare nella stessa rete locale: oggi i nodi si trovano
solo con mDNS. Serve un alias SSH verso la macchina remota, con Linux x86-64.

Uso: python3 -B os/linux/two-hosts.py --remoto <alias ssh> --cartella <dir remota> --uscita <dir>
Tutto è temporaneo: i due nodi sono processi utente, spenti alla fine di ogni giro.
L'API REST dell'autorità resta su 127.0.0.1 e si legge con un tunnel SSH.
"""

import argparse
import http.client
import json
import os
from pathlib import Path
import re
import shlex
import statistics
import subprocess
import sys
from tempfile import TemporaryDirectory
from time import monotonic, sleep, strftime

ap = argparse.ArgumentParser()
ap.add_argument("--remoto", required=True)
ap.add_argument("--cartella", required=True)
ap.add_argument("--giri", type=int, default=3)
ap.add_argument("--round", type=int, default=10)
ap.add_argument("--uscita", type=Path, required=True)
args = ap.parse_args()

HERE = Path(__file__).resolve().parent
TARGET = Path(os.environ.get("CARGO_TARGET_DIR", HERE.parent.parent / "target")).resolve()
sys.path.insert(0, str(HERE))
from sign_transfer import public_key, sign_transfer  # noqa: E402

NODE = TARGET / "release/node"
FIXTURE = TARGET / "debug/examples/os_fixture"
REST_A, GRPC_A, TUNNEL = 18700, 18701, 18710
REST_B, GRPC_B = 18720, 18721
AUTH = "blockrock"
DISCOVERY = re.compile(r"peer scoperto: (\S+) su /ip4/([^/]+)/tcp/\d+")


class Fallito(Exception):
    pass


def require(cond, msg):
    if not cond:
        raise Fallito(msg)


def req(port, path, body=None, timeout=2.0):
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=timeout)
    try:
        if body is None:
            conn.request("GET", path, headers={"Accept": "application/json"})
        else:
            conn.request("POST", path, json.dumps(body),
                         {"Accept": "application/json", "Content-Type": "application/json"})
        r = conn.getresponse()
        return r.status, r.read()
    finally:
        conn.close()


def blocks(port):
    try:
        status, data = req(port, "/blocks", timeout=1.0)
    except (OSError, http.client.HTTPException):
        return None
    return json.loads(data) if status == 200 else None


def wait_len(port, n, limit):
    t0 = monotonic()
    while monotonic() - t0 < limit:
        b = blocks(port)
        if b is not None and len(b) >= n:
            return b, monotonic() - t0
        sleep(0.02)
    raise Fallito(f"porta {port}: {n} blocchi non visti entro {limit} s")


def ssh(cmd, check=True):
    return subprocess.run(["ssh", "-n", "-o", "BatchMode=yes", args.remoto, cmd],
                          capture_output=True, text=True, check=check, timeout=60)


def env_line(env):
    return " ".join(f"{k}={shlex.quote(v)}" for k, v in env.items())


def common_env(pk, allocation):
    return {
        "TRONGRIDAPIKEY": "test-only", "TRON_ADDRESS": "test-only",
        "ROCKET_CLI_COLORS": "false", "ROCKET_LOG_LEVEL": "normal",
        "GENESIS_AUTHORITY": AUTH, "INITIAL_AUTHORITIES": f"{AUTH}:{pk}",
        "GENESIS_ACCOUNTS": ",".join(f"{n}:{k}:{a}" for n, (k, a) in allocation.items()),
        "REGISTRATION_POLICY": "open",
    }


def giro(numero, work, out):
    remote = f"{args.cartella}/giro-{numero}"
    allocation = {"Alice": (public_key(work, "alice"), 100), "Bob": (public_key(work, "bob"), 50)}
    state_a = work / "A"
    state_a.mkdir(mode=0o700)
    pk = subprocess.check_output([FIXTURE, state_a], text=True).strip()
    require(re.fullmatch(r"[0-9a-f]{64}", pk), "chiave dell'autorità non valida")

    ssh(f"rm -rf {remote} && mkdir -p -m 700 {remote}")
    subprocess.run(["scp", "-q", state_a / "authority.key", f"{args.remoto}:{remote}/authority.key"], check=True)
    ssh(f"chmod 600 {remote}/authority.key && cp {args.cartella}/bin/node {remote}/node")

    env_a = common_env(pk, allocation) | {
        "AUTHORITY_NAME": AUTH, "ROCKET_ADDRESS": "127.0.0.1", "ROCKET_PORT": str(REST_A),
        "GRPC_PORT": str(GRPC_A), "CHAIN_PATH": f"{remote}/chain.json",
        "AUTHORITY_KEY_PATH": f"{remote}/authority.key",
    }
    pid_a = ssh(f"cd {remote} || exit 1; setsid nohup env {env_line(env_a)} ./node > a.log 2>&1 < /dev/null & echo $!").stdout.strip()
    require(pid_a.isdigit(), f"PID di A non valido: {pid_a!r}")
    tunnel = subprocess.Popen(["ssh", "-N", "-o", "ExitOnForwardFailure=yes", "-o", "BatchMode=yes",
                               "-L", f"{TUNNEL}:127.0.0.1:{REST_A}", args.remoto])
    node_b = None
    risultati = {"giro": numero}
    try:
        history, t_ready = wait_len(TUNNEL, 1, 30)
        risultati["A_pronto_s"] = round(t_ready, 3)
        nonce = 0
        for _ in range(2):
            tr, txid = sign_transfer(work, nonce)
            status, data = req(TUNNEL, "/transactions", tr)
            require(status == 200 and json.loads(data)["id"] == txid, f"invio ad A: {status} {data!r}")
            history, _ = wait_len(TUNNEL, len(history) + 1, 20)
            nonce += 1

        state_b = work / "B"
        state_b.mkdir(mode=0o700)
        env_b = common_env(pk, allocation) | {
            "AUTHORITY_NAME": "follower", "ROCKET_ADDRESS": "127.0.0.1", "ROCKET_PORT": str(REST_B),
            "GRPC_PORT": str(GRPC_B), "CHAIN_PATH": str(state_b / "chain.json"),
            "AUTHORITY_KEY_PATH": str(state_b / "authority.key"),
        }
        log_b = (out / f"giro-{numero}-B.log").open("w")
        t_launch = monotonic()
        node_b = subprocess.Popen([NODE], cwd=state_b, env=os.environ | env_b,
                                  stdout=log_b, stderr=subprocess.STDOUT)
        synced, t_sync = wait_len(REST_B, len(history), 60)
        require(synced == history, "B ha recuperato una catena diversa da A")
        risultati["B_recupero_s"] = round(t_sync, 3)
        risultati["blocchi_recuperati"] = len(synced)

        tempi_a, tempi_b = [], []
        for _ in range(args.round):
            tr, txid = sign_transfer(work, nonce)
            n = len(history) + 1
            t0 = monotonic()
            status, data = req(TUNNEL, "/transactions", tr)
            require(status == 200 and json.loads(data)["id"] == txid, f"invio ad A: {status} {data!r}")
            seen_a = seen_b = None
            while monotonic() - t0 < 20 and (seen_a is None or seen_b is None):
                if seen_a is None and (b := blocks(TUNNEL)) and len(b) >= n:
                    seen_a = monotonic() - t0
                if seen_b is None and (b := blocks(REST_B)) and len(b) >= n:
                    seen_b = monotonic() - t0
                sleep(0.01)
            require(seen_a is not None and seen_b is not None, f"blocco {n - 1} non visto da A o B")
            tempi_a.append(seen_a)
            tempi_b.append(seen_b)
            history = blocks(TUNNEL)
            nonce += 1

        tr, txid = sign_transfer(work, nonce)
        n = len(history) + 1
        t0 = monotonic()
        status, data = req(REST_B, "/transactions", tr)
        require(status == 200 and json.loads(data)["id"] == txid, f"invio a B (inoltro): {status} {data!r}")
        final_b, t_relay = wait_len(REST_B, n, 30)
        final_a = blocks(TUNNEL)
        require(final_a == final_b, "catene finali di A e B diverse")
        require(final_b[-1]["transactions"][0]["id"] == txid, "transazione inoltrata assente nell'ultimo blocco")
        require(req(TUNNEL, "/balances")[1] == req(REST_B, "/balances")[1], "saldi diversi su A e B")
        nonce += 1

        risultati |= {
            "round": args.round,
            "A_vede_blocco_mediana_s": round(statistics.median(tempi_a), 3),
            "B_vede_blocco_mediana_s": round(statistics.median(tempi_b), 3),
            "B_vede_blocco_max_s": round(max(tempi_b), 3),
            "ritardo_B_meno_A_mediana_ms": round(1000 * statistics.median(b - a for a, b in zip(tempi_a, tempi_b)), 1),
            "inoltro_da_B_s": round(t_relay, 3),
            "blocchi_finali": len(final_b),
            "hash_ultimo": final_b[-1]["hash"],
            "saldi": json.loads(req(REST_B, "/balances")[1]),
        }
    finally:
        if node_b is not None:
            node_b.terminate()
            try:
                node_b.wait(10)
            except subprocess.TimeoutExpired:
                node_b.kill()
        tunnel.terminate()
        ssh(f"kill {pid_a} 2>/dev/null; sleep 2; kill -9 {pid_a} 2>/dev/null; true", check=False)
        log_a = ssh(f"cat {remote}/a.log", check=False).stdout
        (out / f"giro-{numero}-A.log").write_text(log_a)

    log_b_text = (out / f"giro-{numero}-B.log").read_text(errors="replace")
    disc_b = DISCOVERY.findall(log_b_text)
    disc_a = DISCOVERY.findall(log_a)
    risultati["B_scopre_A_su"] = sorted({ip for _, ip in disc_b})
    risultati["A_scopre_B_su"] = sorted({ip for _, ip in disc_a})
    risultati["B_sigilla"] = " sigillato " in log_b_text
    require(not risultati["B_sigilla"], "B ha sigillato un blocco: non deve")
    return risultati


def main():
    args.uscita.mkdir(parents=True, exist_ok=True)
    ssh(f"mkdir -p {args.cartella}/bin")
    subprocess.run(["scp", "-q", NODE, f"{args.remoto}:{args.cartella}/bin/node"], check=True)
    esiti = []
    for numero in range(1, args.giri + 1):
        print(f"Giro {numero}/{args.giri} {strftime('%H:%M:%S')}", flush=True)
        with TemporaryDirectory(prefix="blockrock-rete-") as d:
            try:
                r = giro(numero, Path(d), args.uscita)
                r["esito"] = "ok"
            except (Fallito, OSError, ValueError, KeyError, subprocess.SubprocessError) as e:
                r = {"giro": numero, "esito": f"FALLITO: {e}"}
            print("  " + json.dumps({k: v for k, v in r.items() if k != "saldi"}, ensure_ascii=False), flush=True)
            esiti.append(r)
    (args.uscita / "esiti.json").write_text(json.dumps(esiti, ensure_ascii=False, indent=2))
    ok = sum(r["esito"] == "ok" for r in esiti)
    print(f"RETE VERA: {ok}/{len(esiti)} giri riusciti", flush=True)
    return 0 if ok == len(esiti) else 1


sys.exit(main())
