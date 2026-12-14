# Maintainer: LocalWorkspace contributors
pkgname=localworkspace
pkgver=0.1.0
pkgrel=2
pkgdesc="Local MCP workspace service for AI assistants"
arch=('any')
url="https://github.com/rakmahefa/LocalWorkspace"
license=('MIT')
depends=('python>=3.10' 'python-mcp>=1.9' 'python-starlette>=0.37' 'uvicorn>=0.30')
makedepends=('python-build' 'python-installer' 'python-hatchling' 'python-wheel')
# Pin an immutable upstream snapshot; update _commit and sha256sums with each source release.
_commit=4f808a88085d41929e92d6f83c276ba0f10ae9d8
source=("$pkgname-$pkgver.tar.gz::https://github.com/rakmahefa/LocalWorkspace/archive/$_commit.tar.gz")
sha256sums=('8f86853b4bb30efef27285d5c008aca856477e71677fe679e26d9468ea08673d')

build() {
    cd "$srcdir/LocalWorkspace-$_commit"
    local source_version
    source_version=$(sed -n 's/^[[:space:]]*__version__[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' src/localworkspace/__init__.py)
    if [[ "$source_version" != "$pkgver" ]]; then
        error "pkgver $pkgver does not match source version $source_version"
        return 1
    fi
    python -m build --wheel --no-isolation
}

package() {
    cd "$srcdir/LocalWorkspace-$_commit"
    python -m installer --destdir="$pkgdir" --prefix=/usr dist/*.whl
    install -Dm644 LICENSE "$pkgdir/usr/share/licenses/$pkgname/LICENSE"
}
