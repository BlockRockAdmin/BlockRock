"""Firma trasferimenti Alice -> Bob con la chiave del collaudo corrente."""

import hashlib
import struct
import subprocess


def sign_transfer(directory, nonce):
    key = directory / "alice.pem"
    payload = directory / "transaction.bin"
    sender, receiver, amount = "Alice", "Bob", 7
    message = bytearray(b"blockrock.transaction.v1")
    for account in (sender, receiver):
        name = account.encode()
        message.extend(struct.pack("<Q", len(name)))
        message.extend(name)
    message.extend(struct.pack("<QQ", amount, nonce))
    payload.write_bytes(message)

    if not key.exists():
        subprocess.run(["openssl", "genpkey", "-algorithm", "ED25519", "-out", key], check=True)
    public_der = subprocess.check_output(
        ["openssl", "pkey", "-in", key, "-pubout", "-outform", "DER"]
    )
    prefix = bytes.fromhex("302a300506032b6570032100")
    if not public_der.startswith(prefix) or len(public_der) != len(prefix) + 32:
        raise ValueError("chiave pubblica Ed25519 inattesa")
    signature = subprocess.check_output(
        ["openssl", "pkeyutl", "-sign", "-rawin", "-inkey", key, "-in", payload]
    )
    if len(signature) != 64:
        raise ValueError("firma Ed25519 inattesa")

    registration = {"name": sender, "public_key": public_der[len(prefix):].hex()}
    transaction = {
        "sender": sender,
        "receiver": receiver,
        "amount": amount,
        "nonce": nonce,
        "signature": signature.hex(),
    }
    return registration, transaction, hashlib.sha256(message).hexdigest()
