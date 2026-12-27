import os
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT))
sys.path.insert(0, str(Path(__file__).resolve().parent))

os.environ["CHESS_LEAKS_STRICT"] = "1"      # detector bugs fail tests instead of being skipped
os.environ["CHESS_LEAKS_NO_CACHE"] = "1"    # tests never read or write the disk cache
