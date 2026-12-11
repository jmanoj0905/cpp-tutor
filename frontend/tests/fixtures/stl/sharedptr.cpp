#include <memory>
int main() {
  std::shared_ptr<int> sp = std::make_shared<int>(7);
  std::shared_ptr<int> sp2 = sp;
  std::weak_ptr<int> wp = sp;
  int r = *sp + (int)sp.use_count();
  return r;
}
