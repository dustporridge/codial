package mall;
@Mapper
interface OrderMapper {
    @Insert("insert into orders (id) values (1)")
    void insert();
    @Update("update orders set status=0")
    void cancel();
}
