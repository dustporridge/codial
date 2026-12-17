package mall;
@Mapper
interface StockMapper {
    @Update("update stock set qty=qty-1")
    void reserve();
    @Update("update stock set qty=qty+1")
    void release();
}
