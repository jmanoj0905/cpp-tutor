#include <iostream>
using namespace std;

// Every call waits for the two calls it makes. The Call Tree tab shows them.
int fib(int n) {
    if (n <= 1) {
        return n;
    }
    int a = fib(n - 1);
    int b = fib(n - 2);
    return a + b;
}

int main() {
    int result = fib(4);
    cout << "fib(4) = " << result << endl;
    return 0;
}
