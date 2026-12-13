package shop.order;

@Mapper
public interface OrderMapper {
  boolean isOpen(long id);
  int cancel(long id);
}
