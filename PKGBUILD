# Maintainer: LocalWorkspace contributors
pkgname=localworkspace
pkgver=0.1.0
pkgrel=1
pkgdesc="Second environment de travail local pour assistants IA (MCP)"
arch=('any')
url="https://github.com/your-org/localworkspace"
license=('MIT')
depends=('python' 'python-starlette' 'python-mcp' 'uvicorn')
makedepends=('python-build' 'python-installer' 'python-hatchling' 'python-wheel')
source=("$pkgname-$pkgver.tar.gz")
sha256sums=('SKIP')

build() {
    cd "$srcdir/$pkgname-$pkgver"
    python -m build --wheel --no-isolation
}

package() {
    cd "$srcdir/$pkgname-$pkgver"
    python -m installer --destdir="$pkgdir" dist/*.whl
    install -Dm644 LICENSE "$pkgdir/usr/share/licenses/$pkgname/LICENSE"
}