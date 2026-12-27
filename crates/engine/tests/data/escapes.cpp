// A global pointer into frames that come and go, below callers that show
// only numbers: their frames alone do not make a model plain.
int *into;

int show(int n) {
  int own = n;
  if (n == 1) into = &own;
  if (n > 0) own += show(n - 1);
  return own;
}

int main() {
  int mine = show(3);
  mine += show(2);
  into = nullptr;
  mine += show(0);
  return mine > 0 ? 0 : 1;
}
