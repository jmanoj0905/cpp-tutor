int down(int n) {
    int next = n + 1;
    return down(next);
}
int main() {
    return down(0);
}
