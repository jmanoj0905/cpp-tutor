// An optimized function in an ordinary program: its variables move between
// places, or are nowhere, from one instruction to the next.
__attribute__((noinline, optimize("O1"))) int f(int a, int b, int c, int d, int e, int g, int h, int i, int x) {
  volatile int y = a;
  x += y;
  y = x;
  y += x;
  return y;
}

int main() {
  int j = 0;
  for (int k = 0; k < 3; ++k) {
    j += f(1, 2, 3, 4, 5, 6, 7, 8, 9 + k);
  }
  return j;
}
