from copy import deepcopy
import base64
import json
from pathlib import Path
import shlex
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from fastapi.testclient import TestClient
from server.app import Settings, create_app
from server.gateway import GatewayRegistry, GatewaySource, REMOTE_READ, read_source

ORIGIN = "http://127.0.0.1:5173"
INVITATION = "gateway-test-invitation-not-real"
PASSWORD = "gateway-test-password-not-real"
PLAN = {"versione": 1, "impegni": [{"id": "test-1", "nome": "Impegno sintetico", "stato": "attivo", "rata": 42.50, "prima_rata": "2026-12-01", "fonte": "/private/examples/contratto-di-prova.pdf"}]}


class GatewayTest(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.addCleanup(self.directory.cleanup)
        self.root = Path(self.directory.name)
        self.plan = self.root / "impegni.json"
        self.plan.write_text(json.dumps(PLAN))
        self.config = self.root / "gateway.json"
        self.source = {"id": "impegni", "ownerId": "owner-id", "label": "Archivio di prova", "path": str(self.plan), "adapter": "impegni-v1"}
        self.write_config([self.source])
        self.settings = Settings(database=self.root / "nexus.db", origin=ORIGIN, invitation=INVITATION, gateway_config=self.config)
        self.app = create_app(self.settings)
        self.client = TestClient(self.app, headers={"Origin": ORIGIN})
        self.addCleanup(self.client.close)

    def write_config(self, sources):
        self.config.write_text(json.dumps({"version": 1, "sources": sources}))
        self.config.chmod(0o600)

    def register(self, client=None, username="owner-test"):
        client = client or self.client
        response = client.post("/api/register", json={"username": username, "password": PASSWORD, "displayName": "Test", "invitation": INVITATION})
        self.assertEqual(response.status_code, 201)
        client.headers["X-Nexus-CSRF"] = response.json()["csrf"]

    def owner(self):
        with patch("server.app.secrets.token_hex", return_value="owner-id"):
            self.register()

    def allow(self, source="impegni", categories=None):
        return self.client.put(f"/api/gateway/grants/{source}", json={"categories": categories or ["impegno"]})

    def test_authentication_and_owner_scope(self):
        self.assertEqual(self.client.get("/api/gateway/sources").status_code, 401)
        self.assertEqual(self.client.get("/api/gateway/snapshots/impegni").status_code, 401)
        self.owner()
        result = self.client.get("/api/gateway/sources")
        self.assertEqual(result.status_code, 200)
        self.assertEqual(result.json()["sources"][0]["grantedCategories"], [])
        self.assertNotIn(str(self.plan), result.text)
        self.assertNotIn("owner-id", result.text)
        other = TestClient(self.app, headers={"Origin": ORIGIN})
        self.addCleanup(other.close)
        self.register(other, "another-test")
        self.assertEqual(other.get("/api/gateway/sources").json(), {"sources": []})
        with patch("server.gateway.read_source") as reader:
            self.assertEqual(other.get("/api/gateway/snapshots/impegni").status_code, 404)
            self.assertEqual(other.put("/api/gateway/grants/impegni", json={"categories": ["impegno"]}).status_code, 404)
            reader.assert_not_called()

    def test_grant_required_and_writes_protected_by_csrf(self):
        self.owner()
        with patch("server.gateway.read_source") as reader:
            self.assertEqual(self.client.get("/api/gateway/snapshots/impegni").status_code, 403)
            reader.assert_not_called()
        self.assertEqual(self.client.put("/api/gateway/grants/impegni", headers={"X-Nexus-CSRF": "wrong"}, json={"categories": ["impegno"]}).status_code, 403)
        self.assertEqual(self.client.put("/api/gateway/grants/impegni", headers={"Origin": "https://invalid.example"}, json={"categories": ["impegno"]}).status_code, 403)
        self.assertEqual(self.client.get("/api/gateway/sources").json()["sources"][0]["grantedCategories"], [])

    def test_unsupported_categories_and_unknown_fields_are_rejected(self):
        self.owner()
        for categories in [[], ["spesa"], ["impegno", "impegno"], ["all"]]:
            response = self.client.put("/api/gateway/grants/impegni", json={"categories": categories})
            self.assertEqual(response.status_code, 422)
        self.assertEqual(self.client.put("/api/gateway/grants/impegni", json={"categories": ["impegno"], "ownerId": "other"}).status_code, 422)

    def test_read_only_contractual_values_and_revocation(self):
        self.owner()
        before = self.plan.read_bytes()
        self.assertEqual(self.allow().status_code, 200)
        result = self.client.get("/api/gateway/snapshots/impegni")
        self.assertEqual(result.status_code, 200)
        snapshot = result.json()
        entry = snapshot["items"][0]
        self.assertEqual(snapshot["updatedAtLabel"], "Archivio modificato")
        self.assertEqual(entry["amountCents"], 4250)
        self.assertEqual(entry["amountLabel"], "Rata contrattuale indicata")
        self.assertEqual(entry["documentedDate"], "2026-12-01")
        self.assertEqual(entry["reference"], "contratto-di-prova.pdf")
        self.assertNotIn("/private/", result.text)
        self.assertEqual(self.plan.read_bytes(), before)
        self.assertNotIn("Impegno sintetico", self.client.get("/api/journey").text)
        self.assertEqual(self.client.request("DELETE", "/api/gateway/grants/impegni", json={}).status_code, 200)
        with patch("server.gateway.read_source") as reader:
            self.assertEqual(self.client.get("/api/gateway/snapshots/impegni").status_code, 403)
            reader.assert_not_called()

    def test_revocation_during_read_prevents_returning_data(self):
        self.owner(); self.allow()
        original = GatewayRegistry.read
        def revoke(registry, source):
            snapshot = original(registry, source)
            with self.app.state.database.connect() as db:
                db.execute("DELETE FROM gateway_grants")
            return snapshot
        with patch.object(GatewayRegistry, "read", revoke):
            result = self.client.get("/api/gateway/snapshots/impegni")
        self.assertEqual(result.status_code, 403)
        self.assertNotIn("Impegno sintetico", result.text)

    def test_unavailable_source_is_not_reported_as_empty_and_errors_hide_paths(self):
        self.owner(); self.allow()
        self.plan.unlink()
        result = self.client.get("/api/gateway/snapshots/impegni")
        self.assertEqual(result.status_code, 502)
        self.assertNotIn(str(self.plan), result.text)
        self.assertNotIn("items", result.json())

    def test_malformed_plan_fails_as_a_whole(self):
        self.owner(); self.allow()
        for changes in [{"rata": -1}, {"rata": True}, {"rata": 1.001}, {"prima_rata": "2026-02-30"}, {"stato": "unknown"}, {"nome": " "}]:
            plan = deepcopy(PLAN); plan["impegni"].append({**plan["impegni"][0], **changes})
            self.plan.write_text(json.dumps(plan))
            self.assertEqual(self.client.get("/api/gateway/snapshots/impegni").status_code, 502)
        self.plan.write_bytes(b"x" * 1_000_001)
        self.assertEqual(self.client.get("/api/gateway/snapshots/impegni").status_code, 502)

    def test_categories_filter_standard_snapshot(self):
        self.owner()
        generic = self.root / "mixed.json"
        generic.write_text(json.dumps({"format": "blockrock-gateway-v1", "source": "Example", "updatedAt": "2026-12-07T10:00:00Z", "items": [
            {"title": kind, "kind": kind, "status": "previsto", "note": "", "amountCents": None} for kind in ("impegno", "spesa", "necessita")
        ]}))
        self.write_config([{**self.source, "path": str(generic), "adapter": "blockrock-v1"}])
        app = create_app(self.settings)
        client = TestClient(app, headers=dict(self.client.headers), cookies=dict(self.client.cookies))
        self.addCleanup(client.close)
        self.assertEqual(client.put("/api/gateway/grants/impegni", json={"categories": ["necessita"]}).status_code, 200)
        result = client.get("/api/gateway/snapshots/impegni")
        self.assertEqual(result.status_code, 200)
        self.assertEqual([entry["kind"] for entry in result.json()["items"]], ["necessita"])

    def test_configuration_is_private_and_account_deletion_revokes_grants(self):
        self.config.chmod(0o644)
        with self.assertRaises(ValueError): GatewayRegistry(self.config)
        self.config.chmod(0o600)
        self.write_config([self.source, self.source])
        with self.assertRaises(ValueError): GatewayRegistry(self.config)
        self.owner(); self.allow()
        self.assertEqual(self.client.post("/api/account/delete", json={"password": PASSWORD}).status_code, 200)
        with self.app.state.database.connect() as db:
            self.assertEqual(db.execute("SELECT COUNT(*) FROM gateway_grants").fetchone()[0], 0)

    def test_ssh_uses_fixed_program_literal_path_and_known_host(self):
        path = "/private/a'$(not-a-command).json"
        source = GatewaySource.model_validate({**self.source, "path": path, "transport": "ssh", "sshHost": "nas-test"})
        response = subprocess.CompletedProcess([], 0, stdout=json.dumps({"data": base64.b64encode(json.dumps(PLAN).encode()).decode(), "mtime": 1_800_000_000}).encode(), stderr=b"")
        with patch("server.gateway.subprocess.run", return_value=response) as run:
            raw, updated = read_source(source)
        args = run.call_args.args[0]
        self.assertEqual(shlex.split(args[-1]), ["python3", "-c", REMOTE_READ, path])
        self.assertIn("StrictHostKeyChecking=yes", args)
        self.assertNotIn("shell", run.call_args.kwargs)
        self.assertEqual(json.loads(raw), PLAN)
        self.assertTrue(updated.endswith("Z"))
        with self.assertRaises(ValueError): GatewaySource.model_validate({**self.source, "transport": "ssh", "sshHost": "-bad"})

    def test_dedicated_ssh_config_is_private_literal_and_not_exposed(self):
        ssh_config = self.root / "ssh config'$(not-a-command)"
        ssh_config.write_text("Host nas-test\n  HostName localhost\n")
        ssh_config.chmod(0o600)
        source = GatewaySource.model_validate({**self.source, "transport": "ssh", "sshHost": "nas-test", "sshConfig": str(ssh_config)})
        response = subprocess.CompletedProcess([], 0, stdout=json.dumps({"data": base64.b64encode(json.dumps(PLAN).encode()).decode(), "mtime": 1_800_000_000}).encode(), stderr=b"")
        self.write_config([source.model_dump()])
        self.owner(); self.allow()
        app = create_app(self.settings)
        client = TestClient(app, headers=dict(self.client.headers), cookies=dict(self.client.cookies))
        self.addCleanup(client.close)
        self.assertNotIn(str(ssh_config), client.get("/api/gateway/sources").text)
        with patch("server.gateway.subprocess.run", return_value=response) as run:
            result = client.get("/api/gateway/snapshots/impegni")
        self.assertEqual(result.status_code, 200)
        self.assertEqual(run.call_args.args[0][:3], ["ssh", "-F", str(ssh_config)])
        ssh_config.chmod(0o644)
        with patch("server.gateway.subprocess.run") as run:
            self.assertEqual(client.get("/api/gateway/snapshots/impegni").status_code, 502)
            run.assert_not_called()
        for invalid in ["relative/config", "", "/invalid\x00config"]:
            with self.assertRaises(ValueError): GatewaySource.model_validate({**source.model_dump(), "sshConfig": invalid})

    def test_ssh_failure_and_timeout_are_distinguished_without_private_diagnostics(self):
        self.owner(); self.allow()
        self.write_config([{**self.source, "transport": "ssh", "sshHost": "nas-test"}])
        app = create_app(self.settings)
        client = TestClient(app, headers=dict(self.client.headers), cookies=dict(self.client.cookies))
        self.addCleanup(client.close)
        private_diagnostic = b"Bad owner or permissions on /private/config-example"
        for error in [subprocess.CalledProcessError(255, ["ssh"], stderr=private_diagnostic), subprocess.TimeoutExpired(["ssh"], 10, stderr=private_diagnostic)]:
            with patch("server.gateway.subprocess.run", side_effect=error):
                result = client.get("/api/gateway/snapshots/impegni")
            self.assertEqual(result.status_code, 502)
            self.assertIn("Collegamento SSH", result.json()["detail"])
            self.assertNotIn("/private/", result.text)
            self.assertNotIn("Bad owner", result.text)


if __name__ == "__main__":
    unittest.main()
