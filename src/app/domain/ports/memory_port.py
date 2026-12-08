"""Memory Port for hexagonal architecture."""

from abc import ABC, abstractmethod
from typing import Any, Dict, List, Optional


class MemoryPort(ABC):
    """Abstract base class for memory implementations."""

    @abstractmethod
    async def get_conversation_history(
        self, thread_id: str
    ) -> Optional[List[Dict[str, Any]]]:
        """Get the conversation history of one thread.

        Args:
            thread_id: The conversation thread to read.

        Returns:
            The thread's messages, or None when the thread holds no history.
        """
        pass

    @abstractmethod
    async def clear_conversation_memory(self, thread_id: str) -> bool:
        """Clear the memory of one conversation thread.

        Args:
            thread_id: The conversation thread to clear.

        Returns:
            True if the thread now reads back empty, False otherwise.
        """
        pass

    @abstractmethod
    async def get_longterm_memory(
        self, user_id: str, max_tokens: int = 500
    ) -> Optional[str]:
        """Retrieve a summarized version of a user's long-term memory.

        Args:
            user_id: The user whose memories are read.
            max_tokens: The maximum number of tokens for the summary.

        Returns:
            A summarized string of the user's memories, or None if none exist.
        """
        pass

    @abstractmethod
    async def store_long_term_memory(
        self, user_id: str, content: str, metadata: Optional[Dict[str, Any]] = None
    ) -> bool:
        """Store a memory in long-term storage.

        Args:
            user_id: The user the memory belongs to.
            content: The content to store as memory.
            metadata: Optional metadata for the memory.

        Returns:
            True if successful, False otherwise.
        """
        pass
