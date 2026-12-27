import pytest

from localworkspace.config import Config


@pytest.fixture(autouse=True)
def _isolated_home(tmp_path, monkeypatch):
    monkeypatch.setenv("LOCALWORKSPACE_HOME", str(tmp_path / "lw-home"))


@pytest.fixture
def root(tmp_path):
    d = tmp_path / "project"
    d.mkdir()
    return d


@pytest.fixture
def cfg(root):
    return Config.new([str(root)])
