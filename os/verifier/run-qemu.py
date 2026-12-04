"""Run the BRAU corpus and measure serial latency without QEMU networking."""

import argparse
import json
import math
import os
from pathlib import Path
import re
import selectors
import shutil
import statistics
import struct
import subprocess
import tempfile
import time

FIXTURES = Path(__file__).resolve().parents[2] / "blockrock-core/tests/fixtures/audit"
DEADLINE = 5.0
RESULT = re.compile(rb"BRAU_RESULT ([a-z0-9_]+) (-|[0-9]+) blocks=([0-9]+) tsc=([0-9]+)\r?\n")


def run_guest(accel, elf, brau, brpf):
    command = [
        os.environ.get("QEMU", "qemu-system-x86_64"),
        "-machine", "pc", "-accel", accel, "-m", "64M", "-smp", "1",
        "-nodefaults", "-display", "none", "-monitor", "none", "-serial", "stdio", "-nic", "none",
        "-no-reboot", "-device", "isa-debug-exit,iobase=0xf4,iosize=4",
        "-kernel", str(elf), "-initrd", f"{brau},{brpf}",
    ]
    output = bytearray()
    errors = bytearray()
    first_line = None
    launched = time.monotonic()
    deadline = launched + DEADLINE

    def remaining():
        delay = deadline - time.monotonic()
        if delay <= 0:
            raise TimeoutError
        return delay

    with subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.PIPE) as guest:
        try:
            with selectors.DefaultSelector() as streams:
                streams.register(guest.stdout, selectors.EVENT_READ, output)
                streams.register(guest.stderr, selectors.EVENT_READ, errors)
                while streams.get_map():
                    for key, _ in streams.select(remaining()):
                        data = os.read(key.fd, 4096)
                        if not data:
                            streams.unregister(key.fd)
                            continue
                        key.data.extend(data)
                        if key.data is output and first_line is None and b"\n" in output:
                            first_line = time.monotonic()
            returncode = guest.wait(timeout=remaining())
            stopped = time.monotonic()
        except (TimeoutError, subprocess.TimeoutExpired) as error:
            guest.kill()
            raise RuntimeError(f"timeout {DEADLINE:g} s; COM1={output!r}; stderr={errors!r}") from error
    if stopped > deadline:
        raise RuntimeError(f"spegnimento oltre {DEADLINE:g} s; COM1={output!r}; stderr={errors!r}")
    result = RESULT.fullmatch(output)
    if result is None:
        raise RuntimeError(f"QEMU rc={returncode}; COM1={output!r}; stderr={errors!r}")
    outcome, index, blocks, ticks = result.groups()
    expected_returncode = 33 if outcome == b"ok" else 35
    if returncode != expected_returncode:
        raise RuntimeError(f"QEMU rc={returncode}, atteso {expected_returncode}; COM1={output!r}; stderr={errors!r}")
    if errors:
        print(f"QEMU stderr={errors!r}", flush=True)
    return (
        output.decode().strip(),
        outcome.decode(),
        None if index == b"-" else int(index),
        int(blocks),
        int(ticks),
        (first_line - launched) * 1000,
        (stopped - launched) * 1000,
        returncode,
    )


def test_case(args, case, brau, brpf, version):
    name = case["name"]
    try:
        line, outcome, index, blocks, _, serial_ms, exit_ms, rc = run_guest(
            args.accel, args.elf, brau, brpf
        )
        print(f"v{version} {name}: {line} serial_ms={serial_ms:.3f} exit_ms={exit_ms:.3f} rc={rc}", flush=True)
        expected = (case["outcome"], case["block_index"])
        expected_blocks = case.get("blocks", index)
        if (outcome, index) != expected or (expected_blocks is not None and blocks != expected_blocks):
            raise RuntimeError(f"attesi esito/indice {expected!r}, blocks={expected_blocks}")
        return True
    except RuntimeError as error:
        print(f"FAIL v{version} {name}: {error}", flush=True)
        return False


def test_corpus(args, work):
    manifest = json.loads((FIXTURES / "manifest.json").read_bytes())
    if len(manifest) != 41:
        raise RuntimeError(f"manifest con {len(manifest)} casi, attesi 41")
    profiles = {}
    passed = 0
    for case in manifest:
        profile = case["profile"]
        if profile not in profiles:
            brpf = work / f"{len(profiles)}.brpf"
            subprocess.run([args.host_tool, FIXTURES / profile, brpf], check=True)
            profiles[profile] = brpf
        brau = FIXTURES / case["brau"]
        if "pad_to_bytes" in case:
            size = case["pad_to_bytes"]
            if size < brau.stat().st_size:
                raise RuntimeError(f"{case['name']}: pad_to_bytes minore del file")
            brau = Path(shutil.copyfile(brau, work / "padded.brau"))
            with brau.open("r+b") as padded:
                padded.truncate(size)
        passed += test_case(args, case, brau, profiles[profile], 1)
    print(f"Parità QEMU {args.accel} BRPF v1: {passed}/{len(manifest)}")
    legacy_ok = passed == len(manifest)

    corpus = os.environ.get("BLOCKROCK_REPLAY_CORPUS")
    if corpus is None:
        return legacy_ok
    corpus = Path(corpus)
    replay = json.loads((corpus / "manifest.json").read_bytes())
    passed = sum(
        test_case(args, case, corpus / case["brau"], corpus / case["profile"], 2)
        for case in replay
    )
    print(f"Parità QEMU {args.accel} BRPF v2: {passed}/{len(replay)}")
    return legacy_ok and passed == len(replay)


def segment_sizes(elf):
    image = elf.read_bytes()
    if image[:6] != b"\x7fELF\x01\x01":
        raise RuntimeError("il file deve essere un ELF32 little-endian")
    offset, entry_size, entries = struct.unpack_from("<I10xHH", image, 28)
    loads = []
    for number in range(entries):
        kind, _, _, address, filesz, memsz, _, _ = struct.unpack_from(
            "<8I", image, offset + number * entry_size
        )
        if kind == 1:  # PT_LOAD
            loads.append((address, filesz, memsz))
    return loads


def bench(args, work):
    subprocess.run([args.host_tool, work], check=True)
    brau = work / "bench.brau"
    brpf = work / "bench.brpf"
    if brpf.read_bytes()[:6] != b"BRPF\x02\x00":
        raise RuntimeError("il benchmark richiede un profilo BRPF v2")
    size = args.elf.stat().st_size
    loads = segment_sizes(args.elf)
    print(f"accel={args.accel} runs={args.runs} brpf_version=2 elf_bytes={size} brau_bytes={brau.stat().st_size} brpf_bytes={brpf.stat().st_size}")
    for address, filesz, memsz in loads:
        print(f"PT_LOAD paddr=0x{address:x} filesz={filesz} memsz={memsz}")
    print(f"PT_LOAD memsz_total={sum(memsz for _, _, memsz in loads)}", flush=True)
    serial_samples = []
    tick_samples = []
    for run in range(1, args.runs + 1):
        line, outcome, index, blocks, ticks, serial_ms, exit_ms, rc = run_guest(
            args.accel, args.elf, brau, brpf
        )
        print(f"{run:02d} {line} serial_ms={serial_ms:.3f} exit_ms={exit_ms:.3f} rc={rc}", flush=True)
        if (outcome, index, blocks) != ("ok", None, 101) or ticks == 0:
            raise RuntimeError("attesi genesi, 100 blocchi firmati e un intervallo TSC positivo")
        serial_samples.append(serial_ms)
        tick_samples.append(ticks)

    def p95(samples):
        return sorted(samples)[math.ceil(0.95 * len(samples)) - 1]

    print(f"serial_ms median={statistics.median(serial_samples):.3f} p95={p95(serial_samples):.3f}")
    print(f"tsc median={statistics.median(tick_samples):.1f} p95={p95(tick_samples)}")
    return True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("test", "bench"))
    parser.add_argument("accel", choices=("tcg", "kvm"))
    parser.add_argument("elf", type=Path)
    parser.add_argument("host_tool", type=Path)
    parser.add_argument("--runs", default=30, type=int)
    args = parser.parse_args()
    if args.runs < 1:
        parser.error("--runs deve essere positivo")
    args.elf = args.elf.resolve()
    args.host_tool = args.host_tool.resolve()
    try:
        with tempfile.TemporaryDirectory(prefix="blockrock-verifier-") as directory:
            action = test_corpus if args.mode == "test" else bench
            return 0 if action(args, Path(directory)) else 1
    except (RuntimeError, OSError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"{error}\n")


if __name__ == "__main__":
    raise SystemExit(main())
