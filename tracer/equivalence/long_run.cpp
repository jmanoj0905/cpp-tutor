// Runs well past MAX_STEPS: the trace ends with the "too long" label.
int main() {
  long sum = 0;
  for (int i = 0; i < 400; i++) {
    for (int j = 0; j < 400; j++) {
      sum += (long)i * j;
    }
  }
  return sum > 0 ? 0 : 1;
}
