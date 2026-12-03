"""Firma le transazioni di prova con chiavi Ed25519 tenute sull'host."""

import hashlib
import struct
import subprocess


def public_key(directory, alias):
    key = directory / f"{alias}.pem"
    if not key.exists():
        subprocess.run(["openssl", "genpkey", "-algorithm", "ED25519", "-out", key], check=True)
    public_der = subprocess.check_output(
        ["openssl", "pkey", "-in", key, "-pubout", "-outform", "DER"]
    )
    prefix = bytes.fromhex("302a300506032b6570032100")
    if not public_der.startswith(prefix) or len(public_der) != len(prefix) + 32:
        raise ValueError("chiave pubblica Ed25519 inattesa")
    return public_der[len(prefix):].hex()


def signing_payload(sender, receiver, amount, nonce, payload=None):
    def field(text):
        data = text.encode("utf-8")
        return struct.pack("<Q", len(data)) + data

    message = (b"blockrock.transaction.v1" + field(sender) + field(receiver)
               + struct.pack("<QQ", amount, nonce))
    return message if payload is None else message + b"\x01" + field(payload)


def sign(directory, alias, message):
    payload = directory / "transaction.bin"
    payload.write_bytes(message)
    signature = subprocess.check_output(
        ["openssl", "pkeyutl", "-sign", "-rawin", "-inkey", directory / f"{alias}.pem", "-in", payload]
    )
    if len(signature) != 64:
        raise ValueError("firma Ed25519 inattesa")
    return signature.hex()


def sign_transfer(directory, nonce):
    sender, receiver, amount = "Alice", "Bob", 7
    message = signing_payload(sender, receiver, amount, nonce)
    return {
        "sender": sender,
        "receiver": receiver,
        "amount": amount,
        "nonce": nonce,
        "signature": sign(directory, "alice", message),
    }, hashlib.sha256(message).hexdigest()


def sign_registration(directory, name, alias):
    key = public_key(directory, alias)
    message = signing_payload(name, "Registry", 0, 0, f"register:v1:{key}")
    return {"name": name, "public_key": key, "signature": sign(directory, alias, message)}
