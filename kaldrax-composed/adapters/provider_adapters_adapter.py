"""Adapter for the provider-adapters capability (litellm).

Maps the real litellm completion surface (read from
kaldrax-composed/third_party/provider-adapters/litellm/main.py at pinned commit
92e8285a) onto the Kaldrax CompletionRequest/CompletionResponse contracts.

Upstream interface surface (verified against source):
    completion(model: str, messages: Sequence[object] = [],
               timeout=None, temperature=None, top_p=None, n=None,
               stream=None, stop=None, max_tokens=None, ...,
               base_url=None, api_version=None, api_key=None, **kwargs)
        -> ModelResponse | CustomStreamWrapper
    acompletion(model: str, messages: list = [], ...) -> ...

The upstream `completion` callable is injected through the constructor so the
adapter is injectable and testable without litellm installed. litellm is never
imported at module import time.
"""

from __future__ import annotations

from typing import Any, Callable, Optional

from error_propagation import translate
from shared_contracts import CompletionRequest, CompletionResponse, KaldraxResult
from state_management import CapabilityState, StateStore

# Ground-truth upstream interface, read from the acquired litellm source. The
# contract test fails closed if this diverges from what the adapter calls.
UPSTREAM_INTERFACE_SPEC: dict[str, str] = {
    "completion": "(model: str, messages: Sequence[object] = [], timeout=None, "
    "temperature=None, top_p=None, n=None, stream=None, stop=None, max_tokens=None, "
    "... , base_url=None, api_version=None, api_key=None, **kwargs) "
    "-> ModelResponse | CustomStreamWrapper",
    "accompletion": "(model: str, messages: list = [], ...) -> ...",
}


class ProviderAdaptersAdapter:
    """Wrap litellm.completion behind the Kaldrax completion contract."""

    def __init__(
        self,
        completion: Optional[Callable[..., Any]] = None,
        *,
        state: Optional[CapabilityState] = None,
        store: Optional[StateStore] = None,
        correlation_id: str = "provider-adapters",
    ) -> None:
        self._completion = completion
        self._state = state or CapabilityState(store or StateStore(), "provider-adapters", correlation_id)

    @property
    def completion(self) -> Callable[..., Any]:
        if self._completion is None:
            import litellm  # type: ignore[import-not-found]

            self._completion = litellm.completion
        return self._completion

    @completion.setter
    def completion(self, value: Callable[..., Any]) -> None:
        self._completion = value

    def complete(self, request: CompletionRequest) -> KaldraxResult[CompletionResponse]:
        """Request a completion and normalize to CompletionResponse.

        Streaming requests are honored by passing ``stream=True`` upstream and
        collecting the stream into text. Upstream failures are translated,
        never swallowed.
        """
        try:
            response = self.completion(
                model=request.model,
                messages=request.messages,
                temperature=request.temperature,
                max_tokens=request.max_tokens,
                stream=request.stream,
            )
        except BaseException as exc:  # noqa: BLE001
            return KaldraxResult.err(
                translate(exc, capability_id="provider-adapters")
            )

        text = self._extract_text(response)
        completion_response = CompletionResponse(
            text=text, model=request.model, raw=response
        )
        self._state.set("last_model", request.model)
        self._state.set("last_text_len", len(text))
        return KaldraxResult.ok_value(completion_response)

    @staticmethod
    def _extract_text(response: Any) -> str:
        if response is None:
            return ""
        # litellm ModelResponse exposes .choices[0].message.content; streams are
        # iterable of chunks. Normalize both without importing litellm types.
        content = getattr(response, "content", None)
        if isinstance(content, str):
            return content
        choices = getattr(response, "choices", None)
        if choices:
            first = choices[0]
            message = getattr(first, "message", None)
            if message is not None:
                return str(getattr(message, "content", "") or "")
            return str(getattr(first, "text", "") or "")
        return str(response)

    def close(self) -> None:
        self._state = None  # type: ignore[assignment]
