// Recursive Fibonacci at 18 gives the trace a useful but manageable depth.
int fib(int n) {
  if (n <= 1) return n;
  return fib(n - 1) + fib(n - 2);
}

int main() {
  int result = fib(18);
  return result == 2584 ? 0 : 1;
}
