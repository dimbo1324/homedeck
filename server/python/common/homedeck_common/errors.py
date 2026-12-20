"""Errors of the shared layer. A message never carries a message text, a name, a token or a
secret's value: only what failed and where."""


class CommonError(Exception):
    pass


class ConfigError(CommonError):
    pass


class MissingSecretError(CommonError):
    def __init__(self, name: str, variable: str) -> None:
        super().__init__(
            f"secret `{name}` is missing: neither /run/secrets/{name}, ${variable}_FILE "
            f"nor ${variable} is set"
        )
        self.name = name


class SecretReadError(CommonError):
    pass


class BusError(CommonError):
    pass


class RequestError(BusError):
    def __init__(self, subject: str, reason: str) -> None:
        super().__init__(f"bus request to {subject} failed: {reason}")
        self.subject = subject
        self.reason = reason


class GpuBusyError(CommonError):
    def __init__(self, holder: str) -> None:
        super().__init__(f"the GPU lock is held by {holder}")
        self.holder = holder


class DatabaseError(CommonError):
    pass


class ApiError(CommonError):
    """A failed call to the control API or the agent.

    `code` is the API's error code (`not_found`, `confirmation_required`, ...) or
    `unavailable` / `timeout` / `protocol` when no well-formed error body came back.
    """

    def __init__(self, status: int, code: str, message: str) -> None:
        super().__init__(f"{code} ({status}): {message}")
        self.status = status
        self.code = code
        self.message = message
