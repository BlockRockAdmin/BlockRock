"""Private, account-scoped, read-only gateway sources. No discovery or uploads."""
from __future__ import annotations

import base64
from datetime import date, datetime, timezone
from decimal import Decimal, InvalidOperation
import json
import os
from pathlib import Path
import re
import shlex
import stat
import subprocess
from typing import Literal

from pydantic import BaseModel, ConfigDict, Field, field_validator

MAX_SOURCE_BYTES = 1_000_000
KINDS = ["impegno", "spesa", "necessita"]
Kind = Literal["impegno", "spesa", "necessita"]


def timestamp(value: str) -> str:
    if not re.fullmatch(r"\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d{1,3})?Z", value):
        raise ValueError("Data non valida")
    datetime.fromisoformat(value.replace("Z", "+00:00"))
    return value


def clean_text(value: str) -> str:
    value.encode("utf-8")
    if any(ord(c) < 32 or ord(c) == 127 for c in value):
        raise ValueError("Testo non valido")
    return value.strip()


def required_text(value: str) -> str:
    value = clean_text(value)
    if not value:
        raise ValueError("Testo vuoto")
    return value


class StrictModel(BaseModel):
    model_config = ConfigDict(extra="forbid", strict=True)


class GatewayItem(StrictModel):
    title: str = Field(min_length=1, max_length=160)
    kind: Kind
    status: Literal["previsto", "in_corso", "concluso"]
    note: str = Field(max_length=500)
    amountCents: int | None = Field(ge=0, le=9_007_199_254_740_991)
    amountLabel: str = Field(default="Importo", max_length=80)
    documentedDate: str | None = None
    dateLabel: str = Field(default="Data documentata", max_length=80)
    reference: str = Field(default="", max_length=200)

    _text = field_validator("title", "note", "amountLabel", "dateLabel", "reference")(clean_text)
    _required = field_validator("title", "amountLabel", "dateLabel")(required_text)

    @field_validator("documentedDate")
    @classmethod
    def valid_date(cls, value):
        if value is not None:
            if not re.fullmatch(r"\d{4}-\d{2}-\d{2}", value):
                raise ValueError("Data non valida")
            date.fromisoformat(value)
        return value


class GatewaySnapshot(StrictModel):
    format: Literal["blockrock-gateway-v1"]
    source: str = Field(min_length=1, max_length=120)
    updatedAt: str = Field(max_length=40)
    items: list[GatewayItem] = Field(max_length=500)
    updatedAtLabel: str = Field(default="Aggiornato", max_length=80)

    _timestamp = field_validator("updatedAt")(timestamp)
    _text = field_validator("source", "updatedAtLabel")(required_text)


class GatewaySource(StrictModel):
    id: str = Field(pattern=r"^[a-zA-Z0-9_-]{1,80}$")
    ownerId: str = Field(pattern=r"^[a-zA-Z0-9_-]{1,80}$")
    label: str = Field(min_length=1, max_length=120)
    path: str = Field(min_length=1, max_length=4096)
    transport: Literal["file", "ssh"] = "file"
    adapter: Literal["blockrock-v1", "impegni-v1"] = "blockrock-v1"
    sshHost: str = Field(default="", max_length=120)
    sshConfig: str | None = Field(default=None, min_length=1, max_length=4096)

    _label = field_validator("label")(required_text)

    def model_post_init(self, _context):
        if not Path(self.path).is_absolute() or "\x00" in self.path:
            raise ValueError("Percorso assoluto richiesto")
        if self.transport == "ssh" and not re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9_.-]*", self.sshHost):
            raise ValueError("Alias SSH non valido")
        if self.sshConfig is not None:
            if self.transport != "ssh" or not Path(self.sshConfig).is_absolute() or "\x00" in self.sshConfig:
                raise ValueError("Configurazione SSH privata con percorso assoluto richiesta")

    @property
    def categories(self):
        return ["impegno"] if self.adapter == "impegni-v1" else KINDS.copy()


class GatewayConfig(StrictModel):
    version: Literal[1]
    sources: list[GatewaySource] = Field(max_length=100)


class GatewayUnavailable(Exception):
    pass


class GatewayRegistry:
    def __init__(self, path: Path | None):
        self.sources: list[GatewaySource] = []
        if path is None:
            return
        info = path.stat()
        if not stat.S_ISREG(info.st_mode) or info.st_uid != os.getuid() or info.st_mode & 0o077:
            raise ValueError("La configurazione del gateway deve essere un file privato del servizio (0600)")
        try:
            raw = path.read_bytes()
            if len(raw) > MAX_SOURCE_BYTES:
                raise ValueError("Configurazione troppo grande")
            self.sources = GatewayConfig.model_validate_json(raw).sources
            keys = [(s.ownerId, s.id) for s in self.sources]
            if len(set(keys)) != len(keys):
                raise ValueError("Fonte duplicata")
        except Exception:
            raise ValueError("Configurazione del gateway non valida") from None

    def for_owner(self, owner_id):
        return [source for source in self.sources if source.ownerId == owner_id]

    def find(self, owner_id, source_id):
        return next((source for source in self.for_owner(owner_id) if source.id == source_id), None)

    def read(self, source: GatewaySource) -> GatewaySnapshot:
        try:
            raw, modified = read_source(source)
            if source.adapter == "impegni-v1":
                return adapt_impegni(raw, source.label, modified)
            snapshot = GatewaySnapshot.model_validate_json(raw)
            snapshot.source = source.label
            return snapshot
        except (subprocess.CalledProcessError, subprocess.TimeoutExpired):
            raise GatewayUnavailable("Collegamento SSH alla fonte non riuscito. Verifica la configurazione di Nexus e la disponibilità del NAS. Nessun dato del gateway è stato modificato.") from None
        except Exception:
            # Never include paths, SSH diagnostics or document contents in API errors.
            raise GatewayUnavailable("Fonte non disponibile o formato non valido. Nessun dato del gateway è stato modificato.") from None


# Fixed remote program. The web client can never supply an SSH host or path.
REMOTE_READ = """
import base64, json, os, stat, sys
fd=os.open(sys.argv[1], os.O_RDONLY | os.O_NONBLOCK)
with os.fdopen(fd, 'rb') as f:
    info=os.fstat(f.fileno())
    if not stat.S_ISREG(info.st_mode) or info.st_size>1000000: raise ValueError('source')
    raw=f.read(1000001)
    if len(raw)>1000000: raise ValueError('source')
print(json.dumps({'data':base64.b64encode(raw).decode('ascii'),'mtime':info.st_mtime}))
"""


def read_source(source: GatewaySource):
    if source.transport == "file":
        descriptor = os.open(source.path, os.O_RDONLY | os.O_NONBLOCK)
        with os.fdopen(descriptor, "rb") as stream:
            info = os.fstat(stream.fileno())
            if not stat.S_ISREG(info.st_mode) or info.st_size > MAX_SOURCE_BYTES:
                raise ValueError("Fonte troppo grande o non regolare")
            raw = stream.read(MAX_SOURCE_BYTES + 1)
            modified = info.st_mtime
    else:
        arguments = ["ssh"]
        if source.sshConfig is not None:
            info = Path(source.sshConfig).stat()
            if not stat.S_ISREG(info.st_mode) or info.st_uid != os.getuid() or info.st_mode & 0o077:
                raise ValueError("La configurazione SSH deve essere un file privato del servizio (0600)")
            arguments.extend(["-F", source.sshConfig])
        command = shlex.join(["python3", "-c", REMOTE_READ, source.path])
        result = subprocess.run(
            [*arguments, "-o", "BatchMode=yes", "-o", "ConnectTimeout=5", "-o", "StrictHostKeyChecking=yes", "-o", "ClearAllForwardings=yes", source.sshHost, command],
            capture_output=True, timeout=10, check=True,
        )
        envelope = json.loads(result.stdout)
        raw = base64.b64decode(envelope["data"], validate=True)
        modified = envelope["mtime"]
    if len(raw) > MAX_SOURCE_BYTES:
        raise ValueError("Fonte troppo grande")
    updated = datetime.fromtimestamp(modified, timezone.utc).isoformat(timespec="milliseconds").replace("+00:00", "Z")
    return raw, updated


def adapt_impegni(raw: bytes, label: str, modified: str) -> GatewaySnapshot:
    data = json.loads(raw)
    if type(data.get("versione")) is not int or data["versione"] != 1 or not isinstance(data.get("impegni"), list) or len(data["impegni"]) > 500:
        raise ValueError("Archivio impegni non valido")
    states = {"attivo": "in_corso", "previsto": "previsto", "concluso": "concluso", "estinto": "concluso", "chiuso": "concluso"}
    items = []
    for row in data["impegni"]:
        if type(row.get("rata")) not in (int, float):
            raise ValueError("Rata non valida")
        try:
            amount = Decimal(str(row["rata"])) * 100
            if not amount.is_finite() or amount < 0 or amount != amount.to_integral_value():
                raise ValueError("Rata non valida")
        except InvalidOperation:
            raise ValueError("Rata non valida") from None
        items.append(GatewayItem(
            title=row["nome"], kind="impegno", status=states[row["stato"]],
            note="Condizioni contrattuali documentate. Pagamenti, saldo residuo e scadenza corrente non verificati.",
            amountCents=int(amount), amountLabel="Rata contrattuale indicata",
            documentedDate=row["prima_rata"], dateLabel="Prima rata indicata",
            reference=Path(row.get("fonte", "")).name,
        ))
    return GatewaySnapshot(format="blockrock-gateway-v1", source=label, updatedAt=modified, updatedAtLabel="Archivio modificato", items=items)
