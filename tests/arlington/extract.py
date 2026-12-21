"""Extract mandatory rows from a local Arlington PDF Model checkout."""
import csv
import subprocess
import sys
from pathlib import Path

REVISION = "0983c7dd39f2c7ac82f43c1f492b62187a241384"
TABLES = ("FileTrailer", "Catalog", "PageTreeNodeRoot", "PageTreeNode", "PageObject",
          "FontType0", "FontCIDType2", "FontDescriptorCIDType2")

if __name__ == "__main__":
    repo = Path(sys.argv[1])
    if subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=repo, text=True).strip() != REVISION:
        raise ValueError("Unexpected Arlington revision")
    for version in ("1.7", "2.0"):
        with Path(__file__).with_name(version + ".tsv").open("w", encoding="utf8") as out:
            print("Table", "Key", "Type", "IndirectReference", "Inheritable", "PossibleValues", sep="\t", file=out)
            for table in TABLES:
                path = repo / "tsv" / version / (table + ".tsv")
                with path.open(encoding="utf8") as source:
                    for row in csv.DictReader(source, delimiter="\t"):
                        if row["Required"] == "TRUE":
                            print(table, row["Key"], row["Type"], row["IndirectReference"],
                                  row["Inheritable"], row["PossibleValues"] or "-", sep="\t", file=out)
