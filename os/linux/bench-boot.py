#!/usr/bin/env python3
"""Misura il boot della stessa ISO su quattro combinazioni QEMU."""

import argparse
import http.client
from math import ceil
import os
from pathlib import Path
import re
from select import select
from shutil import copyfile
from statistics import median
import subprocess
import sys
from tempfile import TemporaryDirectory
from time import monotonic, sleep

sys.dont_write_bytecode = True
from checks import (ERRORS, TARGET, Failure, available_port, dump_log, genesis,
                    get_json, launch, outcome, request, require, shutdown_vm)


ISO = TARGET / "blockrock-os/blockrock-os.iso"
OVMF = (Path("/usr/share/ovmf/OVMF.fd"), Path("/usr/share/OVMF/OVMF_CODE_4M.fd"))
# Genesi con autorità blockrock, timestamp 0 e lista di transazioni vuota.
GENESIS_HASH = "2def27215ea20b194097dda3e4a931a02e04f926bab9f327fd86e8a4f3955e91"
ISO_LIMIT = 32 * 1024**2
RAM_LIMIT = 128 * 1024  # KiB
P95_LIMIT = 5  # s, KVM
IDLE_TIME = 30  # s dal primo HTTP 200


def drive_path(path):
    return str(path).replace(",", ",,")


def firmware_options(ovmf, work):
    if ovmf.name == "OVMF_CODE_4M.fd":
        variables = work / "OVMF_VARS_4M.fd"
        copyfile(ovmf.with_name(variables.name), variables)
        return [
            "-drive", f"if=pflash,unit=0,format=raw,readonly=on,file={drive_path(ovmf)}",
            "-drive", f"if=pflash,unit=1,format=raw,file={drive_path(variables)}",
        ]
    return ["-bios", str(ovmf)]


def boot_options(iso, medium):
    drive = f"file={drive_path(iso)},if=none,id=boot,format=raw"
    if medium == "CD-ROM":
        return ["-drive", f"{drive},media=cdrom,readonly=on",
                "-device", "ide-cd,bus=ide.1,drive=boot,bootindex=0"]
    # Disco virtio come nelle VM reali (Proxmox, libvirt). Con ide-hd il firmware
    # e GRUB aggiungevano circa 3,5 s di emulazione IDE (misura del 29/11/2026).
    return ["-drive", f"{drive},media=disk,snapshot=on",
            "-device", "virtio-blk-pci,drive=boot,bootindex=0"]


def wait_health(process, port, started, limit):
    deadline = started + limit
    while process.poll() is None:
        remaining = deadline - monotonic()
        if remaining <= 0:
            raise Failure(f"/health HTTP 200 assente dopo {limit} s")
        try:
            status, body = request(port, "/health", timeout=min(0.4, remaining))
        except (OSError, http.client.HTTPException):
            status = None
        if status == 200:
            ready = monotonic()
            require(ready <= deadline, f"/health HTTP 200 oltre {limit} s")
            require(body == b"OK", f"/health: risposta inattesa {body!r}")
            return ready
        if status is not None:
            raise Failure(f"/health: HTTP {status}, risposta {body!r}")
        sleep(0.05)
    raise Failure(f"QEMU è uscito prima di /health con stato {process.returncode}")


def sample_memory(process, work, ready):
    try:
        status = process.wait(timeout=max(0, ready + IDLE_TIME - monotonic()))
    except subprocess.TimeoutExpired:
        pass
    else:
        raise Failure(f"QEMU è uscito prima del campione RAM con stato {status}")

    reply = os.open(work / "mem.out", os.O_RDONLY | os.O_NONBLOCK)
    try:
        with os.fdopen(os.open(work / "mem.in", os.O_WRONLY | os.O_NONBLOCK), "wb") as channel:
            channel.write(b"meminfo\n")
        deadline = monotonic() + 5
        data = b""
        while b"\n" not in data and len(data) < 128:
            readable, _, _ = select([reply], [], [], max(0, deadline - monotonic()))
            if not readable:
                break
            chunk = os.read(reply, 128)
            if not chunk:
                break
            data += chunk
    finally:
        os.close(reply)

    match = re.fullmatch(rb"BLOCKROCK_MEMINFO ([0-9]+) ([0-9]+)\r?\n", data)
    require(match, f"risposta RAM assente o non valida sulla terza seriale: {data!r}")
    total, available = map(int, match.groups())
    require(0 <= available <= total and total > 0, f"valori RAM non validi: {data!r}")
    used = total - available
    print(f"  MemTotal={total} KiB MemAvailable={available} KiB RAM={used} KiB", flush=True)
    return used


def boot(args, firmware, medium, work, log):
    for name in ("power.in", "power.out", "mem.in", "mem.out"):
        os.mkfifo(work / name, 0o600)
    command = [
        "qemu-system-x86_64", "-accel", args.accel, "-smp", "1", "-m", "256M",
        "-display", "none", "-monitor", "none", "-no-reboot",
        "-serial", "stdio", "-serial", "pipe:power", "-serial", "pipe:mem",
    ]
    if firmware == "UEFI":
        require(args.ovmf is not None, "firmware OVMF assente")
        command += firmware_options(args.ovmf, work)
    command += boot_options(args.iso, medium)
    try:
        port = available_port()
    except OSError as error:
        raise Failure(f"porta REST su 127.0.0.1: {error}") from error
    command += [
        "-netdev", f"user,id=lan,restrict=on,hostfwd=tcp:127.0.0.1:{port}-:8000",
        "-device", "virtio-net-pci,netdev=lan",
    ]
    # QEMU usa TMPDIR per l'overlay temporaneo del disco raw.
    with launch(command, work, log, env={**os.environ, "TMPDIR": str(work)}) as (process, started):
        ready = wait_health(process, port, started, 30 if args.accel == "kvm" else 90)
        elapsed = ready - started
        print(f"  /health HTTP 200 in {elapsed:.3f} s", flush=True)
        blocks = get_json(port, "/blocks")
        require(isinstance(blocks, list) and len(blocks) == 1, "/blocks deve contenere la sola genesi")
        first = genesis(blocks)
        require(first["timestamp"] == 0 and first["hash"] == GENESIS_HASH,
                f"genesi inattesa: {first!r}")
        print(f"  genesi {first['hash']}", flush=True)
        used = sample_memory(process, work, ready)
        shutdown_vm(process, work / "power.in", log)
    return elapsed, used


def series(args, firmware, medium):
    timings = []
    memory = []
    label = f"{firmware} / {medium}"
    for run in range(1, args.runs + 1):
        print(f"{label} ({args.accel}), avvio {run}/{args.runs}", flush=True)
        with TemporaryDirectory(prefix="blockrock-iso-", dir="/tmp") as directory:
            work = Path(directory)
            log = work / "console.log"
            try:
                elapsed, used = boot(args, firmware, medium, work, log)
                timings.append(elapsed)
                memory.append(used)
            except ERRORS as error:
                print(f"  FALLITO: {error}", flush=True)
                dump_log(log)

    passed = len(timings)
    complete = passed == args.runs
    print(f"{label}: {passed}/{args.runs} avvii riusciti", flush=True)
    if timings:
        p95 = sorted(timings)[ceil(0.95 * passed) - 1]
        ram_max = max(memory)
        print(f"  min={min(timings):.3f} s mediana={median(timings):.3f} s p95={p95:.3f} s, "
              f"RAM max={ram_max / 1024:.2f} MiB", flush=True)
    ram_ok = complete and ram_max <= RAM_LIMIT
    ram_result = ("passato" if ram_ok else "fallito") if complete else "non verificato (serie incompleta)"
    print(f"  Budget RAM ≤128 MiB: {ram_result}", flush=True)
    p95_ok = False
    if args.accel == "kvm":
        p95_ok = complete and p95 <= P95_LIMIT
        p95_result = ("passato" if p95_ok else "fallito") if complete else "non verificato (serie incompleta)"
        print(f"  Budget p95 ≤5 s: {p95_result}", flush=True)
    return passed + ram_ok + p95_ok


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--accel", choices=("tcg", "kvm"), default="tcg")
    parser.add_argument("--runs", type=int, default=1, help="avvii per combinazione (default: 1)")
    parser.add_argument("--iso", type=Path, default=ISO)
    parser.add_argument("--ovmf", type=Path, help="firmware UEFI (OVMF.fd o OVMF_CODE_4M.fd)")
    args = parser.parse_args()
    if args.runs < 1:
        parser.error("--runs richiede almeno un avvio per combinazione")
    label = f"ISO {args.accel}, avvii e budget"
    total = 4 * args.runs + 5 + (4 if args.accel == "kvm" else 0)
    try:
        args.iso = args.iso.resolve()
        require(args.iso.is_file(), f"ISO assente: {args.iso}")
        size = args.iso.stat().st_size
        require(size > 0 and os.access(args.iso, os.R_OK), f"ISO vuota o non leggibile: {args.iso}")
    except ERRORS as error:
        print(f"FALLITO: {error}", flush=True)
        return outcome(label, 0, total)
    args.ovmf = args.ovmf or next((path for path in OVMF if path.is_file()), None)
    if args.ovmf is not None:
        args.ovmf = args.ovmf.absolute()
        print(f"UEFI: {args.ovmf}", flush=True)

    iso_ok = size <= ISO_LIMIT
    print(f"ISO: {size} byte ({size / 1024**2:.2f} MiB). "
          f"Budget ≤32 MiB: {'passato' if iso_ok else 'fallito'}", flush=True)
    passed = int(iso_ok)
    for firmware in ("BIOS", "UEFI"):
        for medium in ("CD-ROM", "disco raw"):
            passed += series(args, firmware, medium)
    return outcome(label, passed, total)


if __name__ == "__main__":
    sys.exit(main())
