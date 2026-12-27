int fib(int n) {
    if (n < 2) return n;
    return fib(n - 1) + fib(n - 2);
}
int main() {
    int r = fib(22);
    return r > 0 ? 0 : 1;
}
