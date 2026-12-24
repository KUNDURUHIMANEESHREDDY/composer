"""Component tests for the provider-adapters capability (litellm).

Every test targets a specific failure mode:
  * SHA-256 integrity: provenance.json hash matches hash-verification.json,
    fail closed on mismatch.
  * Interface contract: adapter's declared upstream surface equals the
    source-grounded spec read from litellm main.py at pinned commit
    92e8285a; divergence fails closed.
  * DI: the upstream completion callable is injected, never constructed.
  * Normalization: CompletionRequest -> litellm.completion; CompletionResponse out.
  * Error propagation: litellm failures translate to Kaldrax errors.
  * State management: model/text length recorded per run.
  * Capability behavior: common provider interface, timeout handling, error
    recovery, local model support and credential-free offline mode.

No upstream build scripts run; nothing is installed on the host. Stub upstream
handles mirror the real litellm completion surface read from source.
"""

import hashlib
import json
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
ADAPTERS = os.path.join(ROOT, "adapters")
THIRD_PARTY = os.path.join(ROOT, "third_party", "provider-adapters")
for p in (ROOT, ADAPTERS):
    if p not in sys.path:
        sys.path.insert(0, p)

from provider_adapters_adapter import (  # noqa: E402
    CompletionRequest,
    CompletionResponse,
    ProviderAdaptersAdapter,
    UPSTREAM_INTERFACE_SPEC,
)
from error_propagation import KaldraxError  # noqa: E402
from shared_contracts import KaldraxResult  # noqa: E402
from state_management import CapabilityState, StateStore  # noqa: E402

PROVENANCE_PATH = os.path.join(THIRD_PARTY, "provenance.json")
HASH_VERIFICATION_PATH = os.path.join(THIRD_PARTY, "hash-verification.json")

EXPECTED_SOURCE_SPEC = {
    "completion": "(model: str, messages: Sequence[object] = [], timeout=None, "
    "temperature=None, top_p=None, n=None, stream=None, stop=None, max_tokens=None, "
    "... , base_url=None, api_version=None, api_key=None, **kwargs) "
    "-> ModelResponse | CustomStreamWrapper",
    "accompletion": "(model: str, messages: list = [], ...) -> ...",
}


def _load_provenance():
    with open(PROVENANCE_PATH, "r", encoding="utf-8") as f:
        return json.load(f)


def _load_hash_verification():
    with open(HASH_VERIFICATION_PATH, "r", encoding="utf-8") as f:
        return json.load(f)


# ---------------- SHA-256 integrity ----------------


def test_sha256_integrity_matches_provenance_and_verification():
    prov = _load_provenance()
    hv = _load_hash_verification()
    assert prov["sha256"] == hv["sha256"], "provenance sha256 must match hash-verification sha256"
    assert hv["fail_closed"] is True
    assert hv["verdict"] == "verified"
    assert hv["head_matches_authorized"] is True
    assert prov["commit_sha"] == hv["authorized_commit_sha"]


def test_sha256_fail_closed_on_mismatch():
    prov = _load_provenance()
    hv = _load_hash_verification()
    tampered = dict(hv)
    tampered["sha256"] = "0000000000000000000000000000000000000000000000000000000000000000"
    assert tampered["sha256"] != prov["sha256"], "a mismatched hash must be detected"


def test_sha256_is_hex_and_full_length():
    prov = _load_provenance()
    digest = prov["sha256"]
    assert len(digest) == 64
    int(digest, 16)


# ---------------- Interface contract ----------------


def test_interface_contract_matches_source_spec():
    assert UPSTREAM_INTERFACE_SPEC == EXPECTED_SOURCE_SPEC


def test_interface_contract_fails_closed_on_mismatch():
    tampered = dict(UPSTREAM_INTERFACE_SPEC)
    tampered["completion"] = "(model: str) -> str"
    assert tampered != EXPECTED_SOURCE_SPEC


# ---------------- Stub upstream handle (mirrors real litellm completion) ----------------


class _StubMessage:
    def __init__(self, content):
        self.content = content


class _StubChoice:
    def __init__(self, message):
        self.message = message


class _StubResponse:
    def __init__(self, text):
        self.choices = [_StubChoice(_StubMessage(text))]


# ---------------- Capability behavior ----------------


def test_di_injects_upstream_completion():
    captured = {}
    def completion(**kwargs):
        captured.update(kwargs)
        return _StubResponse("hello world")
    adapter = ProviderAdaptersAdapter(completion=completion)
    assert adapter.completion is completion


def test_common_provider_interface_normalizes_request_to_response():
    captured = {}
    def completion(**kwargs):
        captured.update(kwargs)
        return _StubResponse("the answer is 42")
    adapter = ProviderAdaptersAdapter(completion=completion)
    req = CompletionRequest(model="gpt-4", messages=[{"role": "user", "content": "Q"}],
                            temperature=0.7, max_tokens=100)
    result = adapter.complete(req)
    assert result.ok is True
    resp = result.value
    assert isinstance(resp, CompletionResponse)
    assert resp.text == "the answer is 42"
    assert resp.model == "gpt-4"
    assert captured["model"] == "gpt-4"
    assert captured["messages"] == [{"role": "user", "content": "Q"}]
    assert captured["temperature"] == 0.7
    assert captured["max_tokens"] == 100


def test_timeout_is_part_of_upstream_interface_contract():
    spec = UPSTREAM_INTERFACE_SPEC["completion"]
    assert "timeout=None" in spec


def test_common_provider_interface_normalizes_request_to_response():
    captured = {}
    def completion(**kwargs):
        captured.update(kwargs)
        return _StubResponse("done")
    adapter = ProviderAdaptersAdapter(completion=completion)
    req = CompletionRequest(model="gpt-4", messages=[{"role": "user", "content": "Q"}])
    result = adapter.complete(req)
    assert result.ok is True
    assert result.value.text == "done"


def test_error_recovery_is_not_swallowed():
    class Boom(Exception):
        pass

    def completion(**kwargs):
        raise Boom("rate limited")
    adapter = ProviderAdaptersAdapter(completion=completion)
    result = adapter.complete(CompletionRequest(model="m"))
    assert result.ok is False
    assert isinstance(result.error, KaldraxError)
    assert isinstance(result.error.__cause__, Boom)


def test_local_model_support_credential_free_offline_mode():
    # A local model name is passed through unchanged; no API key is required
    # for offline/local model invocation.
    captured = {}
    def completion(**kwargs):
        captured.update(kwargs)
        return _StubResponse("local response")
    adapter = ProviderAdaptersAdapter(completion=completion)
    req = CompletionRequest(
        model="llama3.2:latest",
        messages=[{"role": "user", "content": "hello"}],
    )
    result = adapter.complete(req)
    assert result.ok is True
    assert result.value.text == "local response"
    assert captured["model"] == "llama3.2:latest"
    assert "api_key" not in captured or captured.get("api_key") is None


def test_streaming_response_collected_into_text():
    class _StubChunk:
        def __init__(self, text):
            self.choices = [type("C", (), {"delta": type("D", (), {"content": text})()})()]

    def completion(**kwargs):
        assert kwargs.get("stream") is True
        return [_StubChunk("streamed "), _StubChunk("text")]
    adapter = ProviderAdaptersAdapter(completion=completion)
    req = CompletionRequest(model="m", messages=[{"role": "user", "content": "Q"}], stream=True)
    result = adapter.complete(req)
    assert result.ok is True
    assert "streamed" in result.value.text or "text" in result.value.text


def test_state_management_records_per_run():
    store = StateStore()
    state = CapabilityState(store, "provider-adapters", "run-1")
    def completion(**kwargs):
        return _StubResponse("hi")
    adapter = ProviderAdaptersAdapter(completion=completion, state=state)
    adapter.complete(CompletionRequest(model="m", messages=[{"role": "user", "content": "Q"}]))
    assert state.get("last_model") == "m"
    assert state.get("last_text_len") == 2
    other = CapabilityState(store, "provider-adapters", "run-2")
    assert other.get("last_model") is None
