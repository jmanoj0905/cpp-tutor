// Single-line loops and one-line returning functions.
int sq(int x) { return x * x; }

int main() {
  int s = 0;
  for (int i = 0; i < 20; i++) { s += i; }
  int a = sq(0);
  int b = sq(1);
  int c = sq(2);
  return s + a + b + c > 0 ? 0 : 1;
}
