"""How a fetch can end other than with a page. Messages are generic on purpose: they travel in
events and logs, and a page or a URL must not."""


class FetchProblem(Exception):  # noqa: N818
    """Base of the outcomes that are a result, not a crash. `status` is the `LinkResult` status."""

    status = "error"

    def __init__(self, reason: str) -> None:
        super().__init__(reason)
        self.reason = reason


class Blocked(FetchProblem):
    status = "blocked"


class TooLarge(FetchProblem):
    status = "too_large"


class Unsupported(FetchProblem):
    status = "unsupported"


class Skipped(FetchProblem):
    status = "skipped"


class HttpFailure(FetchProblem):
    def __init__(self, code: int) -> None:
        super().__init__(f"the server answered {code}")
        self.code = code
        self.status = f"http_{code}"

    @property
    def transient(self) -> bool:
        return self.code in {408, 425, 429, 500, 502, 503, 504}


class PermanentError(FetchProblem):
    status = "error"


class TransientError(FetchProblem):
    """May succeed later: a timeout, a refused connection, a resolver that is down."""

    status = "error"
