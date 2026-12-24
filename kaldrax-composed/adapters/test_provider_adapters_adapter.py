"""Contract tests for the provider-adapters (litellm) adapter.

Failure modes covered:
  * DI: upstream completion callable injected, never constructed.
  * Normalization: CompletionRequest -> litellm.completion; CompletionResponse out.
  * Error propagation: litellm failures translate to Kaldrax errors.
  * State management: model/text length recorded per run.
  * Interface contract: declared upstream surface == source-grounded spec
    (fail closed).
"""

from provider_adapters_adapter import (
    CompletionRequest,
    CompletionResponse,
    ProviderAdaptersAdapter,
    UPSTREAM_INTERFACE_SPEC,
)
from error_propagation import KaldraxError
from state_management import CapabilityState, StateStore

EXPECTED_SOURCE_SPEC = {
    "completion": "(model: str, messages: Sequence[object] = [], timeout=None, "
    "temperature=None, top_p=None, n=None, stream=None, stop=None, max_tokens=None, "
    "... , base_url=None, api_version=None, api_key=None, **kwargs) "
    "-> ModelResponse | CustomStreamWrapper",
    "accompletion": "(model: str, messages: list = [], ...) -> ...",
}


class _StubMessage:
    def __init__(self, content):
        self.content = content


class _StubChoice:
    def __init__(self, message):
        self.message = message


class _StubResponse:
    def __init__(self, text):
        self.choices = [_StubChoice(_StubMessage(text))]


def test_di_injects_upstream_completion():
    captured = {}
    def completion(**kwargs):
        captured.update(kwargs)
        return _StubResponse("hello world")
    adapter = ProviderAdaptersAdapter(completion=completion)
    assert adapter.completion is completion


def test_normalizes_request_to_completion_response():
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


def test_error_propagation_is_not_swallowed():
    class Boom(Exception):
        pass

    def completion(**kwargs):
        raise Boom("rate limited")
    adapter = ProviderAdaptersAdapter(completion=completion)
    result = adapter.complete(CompletionRequest(model="m"))
    assert result.ok is False
    assert isinstance(result.error, KaldraxError)
    assert isinstance(result.error.__cause__, Boom)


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


def test_interface_contract_matches_source_spec():
    assert UPSTREAM_INTERFACE_SPEC == EXPECTED_SOURCE_SPEC
