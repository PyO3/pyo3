__all__ = ["search", "search_sequential", "search_sequential_detached"]

def search(contents: str, needle: str) -> int:
    """
    Searches for the word, parallelized by rayon
    """

def search_sequential(contents: str, needle: str) -> int:
    """
    Searches for a word in a classic sequential fashion
    """

def search_sequential_detached(contents: str, needle: str) -> int: ...
