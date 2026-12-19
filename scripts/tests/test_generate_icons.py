from pathlib import Path

import pytest
from generate_icons import IconSourceError, generate
from PIL import IcnsImagePlugin, IcoImagePlugin, Image


def make_source(path: Path, width: int = 1024, height: int = 1024) -> Path:
    Image.new("RGBA", (width, height), (200, 40, 90, 255)).save(path)
    return path


def test_generates_exact_file_set_and_sizes(tmp_path: Path) -> None:
    out = tmp_path / "icons"
    generate(make_source(tmp_path / "source.png"), out)

    assert sorted(p.name for p in out.iterdir()) == [
        "128x128.png",
        "128x128@2x.png",
        "32x32.png",
        "icon.icns",
        "icon.ico",
        "icon.png",
    ]
    sizes = {
        name: Image.open(out / name).size
        for name in ("32x32.png", "128x128.png", "128x128@2x.png", "icon.png")
    }
    assert sizes == {
        "32x32.png": (32, 32),
        "128x128.png": (128, 128),
        "128x128@2x.png": (256, 256),
        "icon.png": (1024, 1024),
    }

    with Image.open(out / "icon.ico") as ico:
        assert isinstance(ico, IcoImagePlugin.IcoImageFile)
        assert sorted(ico.ico.sizes()) == [
            (16, 16),
            (24, 24),
            (32, 32),
            (48, 48),
            (64, 64),
            (128, 128),
            (256, 256),
        ]

    with Image.open(out / "icon.icns") as icns:
        assert isinstance(icns, IcnsImagePlugin.IcnsImageFile)
        # Pillow's reader exposes only these entries, whichever writer produced the file.
        assert sorted(icns.info["sizes"]) == [
            (16, 16, 2),
            (32, 32, 2),
            (128, 128, 1),
            (128, 128, 2),
            (256, 256, 1),
            (256, 256, 2),
            (512, 512, 1),
            (512, 512, 2),
        ]


@pytest.mark.parametrize(
    ("width", "height", "message"),
    [(1024, 1000, "square"), (512, 512, "at least 1024px")],
)
def test_rejects_bad_source(
    tmp_path: Path, width: int, height: int, message: str
) -> None:
    source = make_source(tmp_path / "source.png", width, height)
    with pytest.raises(IconSourceError, match=message):
        generate(source, tmp_path / "icons")
    assert not (tmp_path / "icons").exists()
