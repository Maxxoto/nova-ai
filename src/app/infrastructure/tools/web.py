"""Web tools for searching and fetching content."""

import asyncio
import ipaddress
import json
import socket
from typing import Any, Callable, List, Optional, Tuple
from urllib.parse import urljoin, urlparse

import aiohttp
from readability import Document
from bs4 import BeautifulSoup
from pydantic import BaseModel, Field, field_validator

from app.infrastructure.tools.base import Tool

# What one source may add to a job. A research job fetches several pages inside
# one step budget, so a host that streams forever must not spend the run on
# bytes nobody reads: the body is read up to this many bytes and no further
# (``docs/prd/research-assistant.md`` R4).
WEB_FETCH_MAX_BYTES = 2_000_000

# A redirect is a URL the page chose, so every hop is checked like the first,
# and a chain longer than this is not a page.
WEB_FETCH_MAX_REDIRECTS = 5

_REDIRECT_STATUSES = frozenset({301, 302, 303, 307, 308})


def read_page_header(title: str, url: str) -> str:
    """The header a read page answers with, before its text.

    The one place this format is written. It is also read: the brief's citation
    check recognises a *fetched* URL by this header and nothing else
    (``sidecar/research.py``: ``FetchedPages.record``), so a change here is
    caught by a test rather than silently dropping every finding in production.

    The title is flattened to one line because the reader matches line by line:
    a ``<title>`` that carries a newline would otherwise put its URL past the
    regex and drop a page that had been read.
    """
    return f"Title: {' '.join(title.split())}\n\nURL: {url}\n\n"


def _public_addresses(host: str, port: Optional[int] = None) -> List[str]:
    """Every address a host resolves to, as literal IP strings.

    This is a blocking resolver call, so callers on the event loop run it under
    ``asyncio.to_thread`` (``_fetch`` does): one slow DNS answer would otherwise
    freeze the whole sidecar, Esc handling included.
    """
    infos = socket.getaddrinfo(host, port, proto=socket.IPPROTO_TCP)
    return [info[4][0].split("%")[0] for info in infos]


def _fetch_rejection(
    url: str,
    resolve: Callable[[str, Optional[int]], List[str]] = _public_addresses,
) -> Optional[str]:
    """Why this URL must not be fetched, or ``None`` when it may be.

    Two rules, both about what a *source* is. The scheme decides which protocol
    speaks — ``file:`` reads the disk the app runs on, ``ftp:`` is not a web
    page. The address decides who answers: a loopback, link-local or private
    host is this machine or this network (``169.254.169.254`` is the cloud
    metadata service), never a page a user asked about.
    """
    try:
        parsed = urlparse(url)
        port = parsed.port
    except ValueError:
        return f"Error: Refusing to fetch {url} — malformed URL"

    if parsed.scheme not in ("http", "https") or not parsed.netloc:
        return (
            f"Error: Refusing to fetch {url} — only http and https pages can be "
            "read, and this URL is not one"
        )
    host = parsed.hostname
    if not host:
        return f"Error: Refusing to fetch {url} — no host in the URL"

    try:
        addresses = resolve(host, port)
    except OSError as exc:
        return f"Error: Refusing to fetch {url} — cannot resolve {host}: {exc}"
    if not addresses:
        return f"Error: Refusing to fetch {url} — {host} resolved to no address"

    for address in addresses:
        try:
            resolved = ipaddress.ip_address(address)
        except ValueError:
            return f"Error: Refusing to fetch {url} — {host} resolved to {address}"
        if not resolved.is_global:
            return (
                f"Error: Refusing to fetch {url} — {host} resolves to {resolved}, "
                "which is not a public address, and a source must be public"
            )
    return None


async def _read_capped(
    response: Any, limit: int = WEB_FETCH_MAX_BYTES
) -> Tuple[str, bool]:
    """Read a response body up to ``limit`` bytes, decoded for its charset.

    Returns the text and whether the body was cut. The cap is on bytes read off
    the socket, not on the characters left after extraction, so a page cannot
    spend the job's window by never ending.
    """
    chunks: List[bytes] = []
    total = 0
    truncated = False
    async for chunk in response.content.iter_chunked(64 * 1024):
        remaining = limit - total
        if len(chunk) > remaining:
            chunks.append(chunk[:remaining])
            total = limit
            truncated = True
            break
        chunks.append(chunk)
        total += len(chunk)
    encoding = getattr(response, "charset", None) or "utf-8"
    try:
        text = b"".join(chunks).decode(encoding, errors="replace")
    except LookupError:
        text = b"".join(chunks).decode("utf-8", errors="replace")
    return text, truncated


def _extract(html: str) -> Tuple[str, str]:
    """The readable part of a page: its title and its text."""
    doc = Document(html)
    title = doc.title() or "No title"
    soup = BeautifulSoup(doc.summary(), "html.parser")
    for script in soup(["script", "style"]):
        script.decompose()
    lines = (line.strip() for line in soup.get_text().splitlines())
    chunks = (phrase.strip() for line in lines for phrase in line.split("  "))
    return title, "\n".join(chunk for chunk in chunks if chunk)


async def _fetch(
    session: Any,
    url: str,
    *,
    headers: dict[str, str],
    timeout: Any,
    extract_readability: bool = True,
    resolve: Callable[[str, Optional[int]], List[str]] = _public_addresses,
) -> str:
    """Fetch one URL, checking every hop, and return what the tool answers.

    ``execute`` owns the ``aiohttp`` session; this function owns the decision, so
    the policy is testable without a network: each hop is validated before it is
    requested and redirects are followed by hand (``allow_redirects=False``) so a
    page cannot redirect the job at an address the first check would have
    refused.
    """
    current = url
    for _ in range(WEB_FETCH_MAX_REDIRECTS + 1):
        # The check resolves the host, and resolving is a blocking call: it runs
        # in a worker thread so a slow answer cannot stall the event loop.
        rejection = await asyncio.to_thread(_fetch_rejection, current, resolve)
        if rejection is not None:
            return rejection
        try:
            async with session.get(
                current,
                headers=headers,
                timeout=timeout,
                allow_redirects=False,
            ) as response:
                if response.status in _REDIRECT_STATUSES:
                    location = response.headers.get("Location")
                    if not location:
                        return (
                            f"Error: HTTP {response.status} when fetching "
                            f"{current} — a redirect with no Location"
                        )
                    current = urljoin(current, location)
                    continue
                if response.status != 200:
                    return f"Error: HTTP {response.status} when fetching {current}"
                html, truncated = await _read_capped(response)
        except aiohttp.ClientError as exc:
            return f"Error fetching URL: Network error - {exc}"
        except Exception as exc:  # noqa: BLE001 — the tool answers, it never raises
            return f"Error fetching URL: {exc}"

        title, text = _extract(html) if extract_readability else ("No title", html)
        # One source is one page of text, however many bytes it shipped.
        max_length = 10000
        if len(text) > max_length:
            text = (
                text[:max_length]
                + f"\n\n[Content truncated. Total length: {len(text)} chars]"
            )
        if truncated:
            text += f"\n\n[Source truncated at {WEB_FETCH_MAX_BYTES} bytes]"
        return read_page_header(title, current) + text

    return (
        f"Error: Refusing to fetch {url} — more than {WEB_FETCH_MAX_REDIRECTS} "
        "redirects in a row"
    )


class WebSearchParams(BaseModel):
    """Parameters for web search."""

    query: str = Field(description="Search query")
    count: int = Field(
        default=5, ge=1, le=20, description="Number of results to return"
    )

    @field_validator("query")
    @classmethod
    def query_must_not_be_empty(cls, v: str) -> str:
        if not v.strip():
            raise ValueError("query cannot be empty")
        return v


class WebFetchParams(BaseModel):
    """Parameters for web fetch."""

    url: str = Field(description="URL to fetch")
    extract_readability: bool = Field(
        default=True,
        description="Whether to extract readable content using Readability",
    )


class WebSearchTool(Tool):
    """Tool to search the web using Brave Search API."""

    BRAVE_SEARCH_URL = "https://api.search.brave.com/res/v1/web/search"

    def __init__(self, api_key: Optional[str] = None):
        """Initialize web search tool.

        Args:
            api_key: Brave Search API key
        """
        self.api_key = api_key

    @property
    def name(self) -> str:
        return "web_search"

    @property
    def description(self) -> str:
        if not self.api_key:
            return "Web search (Brave API key not configured)"
        return "Search the web using Brave Search API. Returns search results with titles, URLs, and snippets."

    @property
    def param_model(self) -> type[BaseModel]:
        return WebSearchParams

    async def execute(self, query: str, count: int = 5) -> str:
        """Execute web search.

        Args:
            query: Search query
            count: Number of results

        Returns:
            Search results or error
        """
        if not self.api_key:
            return "Error: Brave Search API key not configured. Set BRAVE_API_KEY environment variable."

        try:
            headers = {
                "Accept": "application/json",
                "X-Subscription-Token": self.api_key,
            }

            params = {
                "q": query,
                "count": min(count, 20),
            }

            async with aiohttp.ClientSession() as session:
                async with session.get(
                    self.BRAVE_SEARCH_URL,
                    headers=headers,
                    params=params,
                    timeout=aiohttp.ClientTimeout(total=10),
                ) as response:
                    if response.status != 200:
                        error_text = await response.text()
                        return f"Error: Search API returned {response.status}: {error_text}"

                    data = await response.json()

                    results = data.get("web", {}).get("results", [])

                    if not results:
                        return f"No results found for: {query}"

                    formatted_results = []
                    for i, result in enumerate(results[:count], 1):
                        title = result.get("title", "No title")
                        url = result.get("url", "")
                        description = result.get("description", "No description")

                        formatted_results.append(
                            f"{i}. {title}\n   URL: {url}\n   {description}\n"
                        )

                    return "\n".join(formatted_results)

        except Exception as e:
            return f"Error searching web: {str(e)}"


class WebFetchTool(Tool):
    """Tool to fetch and extract content from web pages."""

    def __init__(self):
        """Initialize web fetch tool."""
        pass

    @property
    def name(self) -> str:
        return "web_fetch"

    @property
    def description(self) -> str:
        return "Fetch and extract readable content from a URL. Useful for reading articles, documentation, etc."

    @property
    def param_model(self) -> type[BaseModel]:
        return WebFetchParams

    async def execute(self, url: str, extract_readability: bool = True) -> str:
        """Fetch and extract content from URL.

        Args:
            url: URL to fetch

        Returns:
            Extracted content or error
        """
        headers = {
            "User-Agent": "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36"
        }
        async with aiohttp.ClientSession() as session:
            return await _fetch(
                session,
                url,
                headers=headers,
                timeout=aiohttp.ClientTimeout(total=30),
                extract_readability=extract_readability,
            )
